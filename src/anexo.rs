//! `op anexar ARQUIVO [--titulo T]`: o Otto deixa um arquivo para o usuário conferir no celular
//! ("este é o print da resposta final", "este é o documento").
//!
//! O arquivo é copiado para uma pasta própria e registrado num índice. O `op serve` só entrega
//! o que está nesse índice, e pelo identificador: o celular nunca manda caminho de arquivo.

use crate::escuta::agora_ms;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Tamanho máximo de um anexo.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;
const TIPOS: [&str; 5] = ["png", "jpg", "pdf", "md", "txt"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Anexo {
    pub id: String,
    pub titulo: String,
    /// Nome original do arquivo, só para mostrar.
    pub nome: String,
    /// png | jpg | pdf | md | txt
    pub tipo: String,
    pub tamanho: u64,
    pub quando_ms: u64,
}

pub fn raiz() -> PathBuf {
    if let Some(p) = std::env::var_os("OP_ANEXOS") {
        return PathBuf::from(p);
    }
    dados().join("anexos")
}

fn dados() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
        .join("operador")
}

/// Tipo aceito, pela extensão do nome.
fn tipo_de(nome: &str) -> Option<&'static str> {
    let ext = Path::new(nome).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("png"),
        "jpg" | "jpeg" => Some("jpg"),
        "pdf" => Some("pdf"),
        "md" | "markdown" => Some("md"),
        "txt" => Some("txt"),
        _ => None,
    }
}

pub fn mime(tipo: &str) -> &'static str {
    match tipo {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "pdf" => "application/pdf",
        // Texto e Markdown saem sempre como texto puro: o navegador nunca os trata como página.
        _ => "text/plain; charset=utf-8",
    }
}

/// O conteúdo é mesmo do tipo que a extensão diz?
fn conteudo_confere(tipo: &str, bytes: &[u8]) -> bool {
    match tipo {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "pdf" => bytes.starts_with(b"%PDF-"),
        _ => std::str::from_utf8(bytes).is_ok_and(|t| !t.contains('\0')),
    }
}

/// Identificador: 16 dígitos hexadecimais minúsculos, e nada mais.
pub fn id_valido(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn novo_id() -> Result<String> {
    use std::io::Read;
    let mut b = [0u8; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// De onde o Otto pode anexar: arquivos comuns dentro da pasta do usuário, fora de pastas
/// ocultas (chaves, configurações) e de `secrets`. As pastas de trabalho do próprio Otto
/// (`livres`) são a exceção às ocultas. `caminho` já vem resolvido (sem `..` nem links).
fn fonte_permitida(caminho: &Path, casa: &Path, livres: &[PathBuf]) -> Result<(), String> {
    let Ok(relativo) = caminho.strip_prefix(casa) else {
        return Err("só anexo arquivos da pasta do usuário".into());
    };
    let partes: Vec<String> = relativo.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    if partes.iter().any(|p| p.eq_ignore_ascii_case("secrets")) {
        return Err("não anexo nada de uma pasta de segredos".into());
    }
    if livres.iter().any(|l| caminho.starts_with(l)) {
        return Ok(());
    }
    if partes.iter().any(|p| p.starts_with('.')) {
        return Err("não anexo arquivos de pastas ocultas".into());
    }
    Ok(())
}

fn limpar(texto: &str, max: usize) -> String {
    let t: String = texto.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

fn ler_indice(raiz: &Path) -> Vec<Anexo> {
    std::fs::read_to_string(raiz.join("indice.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Anexo>(l).ok())
        // O índice é a única fonte de nomes de arquivo: só vale linha bem formada.
        .filter(|a| id_valido(&a.id) && TIPOS.contains(&a.tipo.as_str()))
        .collect()
}

/// Copia o arquivo para a pasta de anexos e o registra.
pub fn registrar_em(raiz: &Path, origem: &Path, titulo: Option<&str>, casa: &Path, livres: &[PathBuf]) -> Result<Anexo> {
    let real = origem.canonicalize().with_context(|| format!("não achei o arquivo {}", origem.display()))?;
    let meta = std::fs::metadata(&real)?;
    ensure!(meta.is_file(), "{} não é um arquivo", origem.display());
    if let Err(m) = fonte_permitida(&real, casa, livres) {
        bail!("{m}");
    }
    let nome = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tipo = tipo_de(&nome).context("só anexo png, jpg, pdf, md e txt")?;
    ensure!(meta.len() > 0, "o arquivo está vazio");
    ensure!(meta.len() <= MAX_BYTES, "o arquivo passa de {} MB", MAX_BYTES / 1024 / 1024);
    let bytes = std::fs::read(&real)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "o arquivo passa de {} MB", MAX_BYTES / 1024 / 1024);
    ensure!(conteudo_confere(tipo, &bytes), "o conteúdo não é de um arquivo {tipo}");
    std::fs::create_dir_all(raiz)?;
    let id = novo_id()?;
    let destino = raiz.join(format!("{id}.{tipo}"));
    std::fs::write(&destino, &bytes)?;
    let nome_limpo = limpar(&nome, 120);
    let titulo = titulo.map(|t| limpar(t, 120)).filter(|t| !t.is_empty()).unwrap_or_else(|| nome_limpo.clone());
    let a = Anexo { id, titulo, nome: nome_limpo, tipo: tipo.to_string(), tamanho: bytes.len() as u64, quando_ms: agora_ms() as u64 };
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(raiz.join("indice.jsonl"))?;
    writeln!(f, "{}", serde_json::to_string(&a)?)?;
    Ok(a)
}

/// Anexos registrados, do mais novo ao mais antigo.
pub fn listar_em(raiz: &Path) -> Vec<Anexo> {
    let mut v = ler_indice(raiz);
    v.sort_by_key(|a| std::cmp::Reverse(a.quando_ms));
    v
}

/// Abre um anexo pelo identificador. O caminho no disco é montado só com o que está no
/// índice (identificador e tipo já validados); o que veio de fora serve apenas para procurar.
pub fn abrir_em(raiz: &Path, id: &str) -> Result<(Anexo, Vec<u8>)> {
    ensure!(id_valido(id), "anexo inválido");
    let a = ler_indice(raiz).into_iter().find(|a| a.id == id).context("anexo não registrado")?;
    let caminho = raiz.join(format!("{}.{}", a.id, a.tipo));
    let meta = std::fs::symlink_metadata(&caminho).context("o arquivo do anexo sumiu")?;
    ensure!(meta.is_file(), "anexo inválido");
    ensure!(meta.len() <= MAX_BYTES, "anexo grande demais");
    let bytes = std::fs::read(&caminho)?;
    Ok((a, bytes))
}

fn casa() -> PathBuf {
    let c = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    c.canonicalize().unwrap_or(c)
}

/// Pastas ocultas de onde o Otto pode anexar: as dele (capturas e trabalho dos tentáculos).
fn livres() -> Vec<PathBuf> {
    [crate::acao::pasta_estado(), dados()].into_iter().map(|p| p.canonicalize().unwrap_or(p)).collect()
}

pub fn listar() -> Vec<Anexo> {
    listar_em(&raiz())
}

pub fn abrir(id: &str) -> Result<(Anexo, Vec<u8>)> {
    abrir_em(&raiz(), id)
}

pub fn registrar(origem: &Path, titulo: Option<&str>) -> Result<Anexo> {
    registrar_em(&raiz(), origem, titulo, &casa(), &livres())
}

/// `op anexar ARQUIVO [--titulo T]`
pub fn comando(args: &[String]) -> Result<Value> {
    let mut r = args.to_vec();
    let titulo = match r.iter().position(|a| a == "--titulo" || a == "--título") {
        Some(i) if i + 1 < r.len() => {
            let t = r.remove(i + 1);
            r.remove(i);
            Some(t)
        }
        _ => None,
    };
    ensure!(r.len() == 1, "use: op anexar ARQUIVO [--titulo \"TÍTULO\"]  (ou `op anexar --tela` para a tela de agora)");
    let caminho = match r[0].strip_prefix("~/") {
        Some(resto) => casa().join(resto),
        None => PathBuf::from(&r[0]),
    };
    let a = registrar(&caminho, titulo.as_deref())?;
    Ok(json!({ "ok": true, "anexo": a.titulo, "tipo": a.tipo, "tamanho": a.tamanho, "nota": "Está na aba Arquivos do celular do usuário. Diga a ele em uma frase o que anexou." }))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Pasta de teste dentro do projeto (fora de /tmp e de pastas ocultas).
    fn pasta(nome: &str) -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/teste-anexos").join(nome);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p.canonicalize().unwrap()
    }

    #[test]
    fn registra_lista_e_abre() {
        let p = pasta("registro");
        let (raiz, casa) = (p.join("anexos"), p.clone());
        std::fs::write(p.join("nota final.md"), "# Resultado\n\nTudo certo, com acentuação.").unwrap();
        std::fs::write(p.join("print.PNG"), b"\x89PNG\r\n\x1a\nresto").unwrap();
        let a = registrar_em(&raiz, &p.join("nota final.md"), Some("  Relatório\nfinal  "), &casa, &[]).unwrap();
        assert_eq!((a.titulo.as_str(), a.tipo.as_str(), a.nome.as_str()), ("Relatório final", "md", "nota final.md"));
        assert!(id_valido(&a.id));
        let b = registrar_em(&raiz, &p.join("print.PNG"), None, &casa, &[]).unwrap();
        assert_eq!((b.titulo.as_str(), b.tipo.as_str()), ("print.PNG", "png"));
        let lista = listar_em(&raiz);
        assert_eq!(lista.len(), 2);
        let (aberto, bytes) = abrir_em(&raiz, &a.id).unwrap();
        assert_eq!(aberto.titulo, "Relatório final");
        assert_eq!(bytes, "# Resultado\n\nTudo certo, com acentuação.".as_bytes());
        // O original pode sumir: o anexo é uma cópia.
        std::fs::remove_file(p.join("nota final.md")).unwrap();
        assert!(abrir_em(&raiz, &a.id).is_ok());
    }

    #[test]
    fn so_entrega_o_que_foi_registrado() {
        let p = pasta("protecao");
        let (raiz, casa) = (p.join("anexos"), p.clone());
        std::fs::write(p.join("a.txt"), "registrado").unwrap();
        let a = registrar_em(&raiz, &p.join("a.txt"), None, &casa, &[]).unwrap();
        // Um arquivo posto na pasta sem passar pelo registro não sai.
        std::fs::write(raiz.join("0123456789abcdef.txt"), "intruso").unwrap();
        assert!(abrir_em(&raiz, "0123456789abcdef").is_err());
        std::fs::write(p.join("segredo.txt"), "fora da pasta de anexos").unwrap();
        for ruim in [
            "",
            "../segredo",
            "../segredo.txt",
            "..%2Fsegredo.txt",
            "/etc/passwd",
            "indice.jsonl",
            "0123456789ABCDEF",
            "0123456789abcde",
            "0123456789abcdef0",
            "0123456789abcde/",
            "0123456789abcd..",
            &format!("{}.txt", a.id),
            &format!("{}/../../segredo.txt", a.id),
            &format!("./{}", a.id),
            &format!("{}\0", a.id),
        ] {
            assert!(abrir_em(&raiz, ruim).is_err(), "deveria recusar {ruim:?}");
        }
        // Linha forjada no índice com caminho no lugar do id ou do tipo: ignorada.
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(raiz.join("indice.jsonl")).unwrap();
        writeln!(f, r#"{{"id":"../segredo","titulo":"x","nome":"x","tipo":"txt","tamanho":1,"quando_ms":1}}"#).unwrap();
        writeln!(f, r#"{{"id":"aaaaaaaaaaaaaaaa","titulo":"x","nome":"x","tipo":"txt/../../segredo.txt","tamanho":1,"quando_ms":1}}"#).unwrap();
        assert_eq!(listar_em(&raiz).len(), 1);
        assert!(abrir_em(&raiz, "aaaaaaaaaaaaaaaa").is_err());
        // Link no lugar do arquivo registrado: não segue.
        let no_disco = raiz.join(format!("{}.txt", a.id));
        std::fs::remove_file(&no_disco).unwrap();
        std::os::unix::fs::symlink(p.join("segredo.txt"), &no_disco).unwrap();
        assert!(abrir_em(&raiz, &a.id).is_err());
    }

    #[test]
    fn recusa_tipo_tamanho_e_origem() {
        let p = pasta("recusas");
        let (raiz, casa) = (p.join("anexos"), p.clone());
        let tenta = |nome: &str, conteudo: &[u8]| {
            let c = p.join(nome);
            std::fs::create_dir_all(c.parent().unwrap()).unwrap();
            std::fs::write(&c, conteudo).unwrap();
            registrar_em(&raiz, &c, None, &casa, &[p.join(".cache/operador")])
        };
        assert!(tenta("pagina.html", b"<script>").is_err());
        assert!(tenta("programa.sh", b"#!/bin/sh").is_err());
        assert!(tenta("sem-extensao", b"texto").is_err());
        // Extensão de imagem com outro conteúdo.
        assert!(tenta("falso.png", b"<html>").is_err());
        assert!(tenta("falso.pdf", b"MZ").is_err());
        assert!(tenta("binario.txt", &[0xff, 0xfe, 0x00]).is_err());
        assert!(tenta("vazio.txt", b"").is_err());
        // Pastas ocultas e de segredos ficam de fora; a pasta de trabalho do Otto, não.
        assert!(tenta(".ssh/chave.txt", b"chave").is_err());
        assert!(tenta("repo/secrets/nota.txt", b"chave").is_err());
        assert!(tenta(".config/operador/celular.txt", b"codigo").is_err());
        assert!(tenta(".cache/operador/tela.jpg", &[0xff, 0xd8, 0xff, 0xe0]).is_ok());
        assert!(tenta("Documentos/ok.pdf", b"%PDF-1.7").is_ok());
        // Fora da pasta do usuário.
        assert!(registrar_em(&raiz, Path::new("/etc/hostname"), None, &casa, &[]).is_err());
        // Link que aponta para uma pasta oculta: vale o destino, não o nome do link.
        std::os::unix::fs::symlink(p.join(".ssh/chave.txt"), p.join("inocente.txt")).unwrap();
        assert!(registrar_em(&raiz, &p.join("inocente.txt"), None, &casa, &[]).is_err());
        // Grande demais.
        let grande = p.join("grande.txt");
        let f = std::fs::File::create(&grande).unwrap();
        f.set_len(MAX_BYTES + 1).unwrap();
        assert!(registrar_em(&raiz, &grande, None, &casa, &[]).is_err());
        assert_eq!(listar_em(&raiz).len(), 2);
    }

    #[test]
    fn tipos_e_identificadores() {
        assert_eq!(tipo_de("Foto.JPEG"), Some("jpg"));
        assert_eq!(tipo_de("a.b.md"), Some("md"));
        assert_eq!(tipo_de("x.svg"), None);
        assert_eq!(mime("md"), "text/plain; charset=utf-8");
        assert!(id_valido("00ff00ff00ff00ff"));
        assert!(!id_valido("00ff00ff00ff00fg"));
    }
}
