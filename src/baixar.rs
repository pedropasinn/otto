//! `op baixar "NOME DO LINK"… [--pasta DIR] [--nome ARQUIVO]`: baixa um ou mais arquivos de
//! uma página num comando só. Aciona o link, resolve a janela de "salvar" se ela aparecer e
//! só volta quando o arquivo está inteiro no disco. Sem isso, cada arquivo custava três ou
//! quatro passos com captura de tela.
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

fn op(args: &[&str]) -> Value {
    let exe = std::env::current_exe().unwrap_or_else(|_| "op".into());
    let o = Command::new(exe).args(args).output();
    o.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or(json!({ "ok": false, "erro": "comando interno sem resposta" }))
}

/// Janela de escolher onde salvar (do portal, do GTK ou do próprio navegador).
pub fn e_dialogo_de_salvar(classe: &str, titulo: &str) -> bool {
    let (c, t) = (classe.to_lowercase(), titulo.to_lowercase());
    c.contains("chooser") || c.contains("folio") && (t.contains("sav") || t.contains("salv")) || c.contains("xdg-desktop-portal")
        || ["wants to save", "quer salvar", "save file", "save as", "salvar como", "salvar arquivo"].iter().any(|x| t.contains(x))
}

/// Arquivos que apareceram (ou mudaram) na casa do usuário desde `desde`, fora de pastas ocultas.
fn novos(desde: SystemTime, amplo: bool) -> Vec<PathBuf> {
    fn andar(p: &std::path::Path, nivel: u8, desde: SystemTime, r: &mut Vec<PathBuf>) {
        let Ok(l) = std::fs::read_dir(p) else { return };
        for e in l.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if nome.starts_with('.') || matches!(nome.as_str(), "target" | "node_modules") {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if nivel < 4 {
                    andar(&e.path(), nivel + 1, desde, r);
                }
            } else if m.modified().is_ok_and(|t| t >= desde) {
                r.push(e.path());
            }
        }
    }
    let mut r = Vec::new();
    let casa = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    if amplo {
        andar(&casa, 0, desde, &mut r);
    } else {
        // Só onde download costuma cair: a casa inteira pega arquivo que outro agente gravou.
        for d in ["Downloads", "Documents", "Documentos", "Desktop", "Pictures", "Imagens", "Vídeos", "Videos"] {
            andar(&casa.join(d), 4, desde, &mut r);
        }
    }
    r
}

fn incompleto(p: &std::path::Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()), Some("crdownload" | "part" | "tmp" | "download"))
}

fn um(link: &str, nome: Option<&str>, pasta: Option<&str>) -> Result<Value> {
    let t = Instant::now();
    let desde = SystemTime::now() - Duration::from_millis(200);
    let antes: Vec<String> = crate::hypr::janelas()?.into_iter().map(|j| j.address).collect();
    let a = op(&["acionar", link]);
    ensure!(a["ok"] == true, "não achei \"{link}\" para baixar: {}", a["erro"].as_str().unwrap_or("sem detalhe"));
    let mut dialogo = false;
    let mut arquivo: Option<PathBuf> = None;
    let mut permitiu = false;
    while t.elapsed() < Duration::from_secs(45) {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(j) = crate::hypr::janelas()?.into_iter().find(|j| !antes.contains(&j.address) && e_dialogo_de_salvar(&j.class, &j.title)) {
            dialogo = true;
            let foco = format!("{{\"focar\":\"{}\"}}", j.address);
            let passos = match nome {
                Some(n) => format!("[{foco},{{\"tecla\":\"ctrl+a\"}},{{\"digitar\":{}}},{{\"tecla\":\"enter\"}}]", serde_json::to_string(n)?),
                None => format!("[{foco},{{\"tecla\":\"enter\"}}]"),
            };
            let l = op(&["lote", &passos]);
            // A janela fechou? Se o Enter não bastou, tenta o botão pelo nome.
            let aberta = |espera: u64| {
                let fim = Instant::now() + Duration::from_millis(espera);
                loop {
                    let ainda = crate::hypr::janelas().map(|l| l.iter().any(|x| x.address == j.address)).unwrap_or(false);
                    if !ainda || Instant::now() >= fim {
                        return ainda;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            };
            if aberta(1500) {
                for botao in ["Salvar", "Save"] {
                    if op(&["acionar", botao])["ok"] == true && !aberta(1200) {
                        break;
                    }
                }
            }
            if aberta(300) {
                bail!("a janela de salvar \"{}\" continua aberta ({}); clique no botão de salvar dela e confira o arquivo", j.title, l["erro"].as_str().unwrap_or("o Enter não bastou"));
            }
        }
        // Com nome escolhido na janela de salvar, o arquivo pode ter ido para a última pasta
        // usada, qualquer que seja: aí procuro pelo nome na casa toda.
        let l: Vec<PathBuf> = match nome {
            Some(n) if dialogo && t.elapsed() > Duration::from_secs(3) => novos(desde, true).into_iter().filter(|p| p.file_name().is_some_and(|f| f.to_string_lossy() == n)).collect(),
            _ => novos(desde, false),
        };
        if l.iter().any(|p| incompleto(p)) {
            continue; // ainda baixando
        }
        if let Some(p) = l.into_iter().filter(|p| !incompleto(p)).max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok()) {
            arquivo = Some(p);
            break;
        }
        // O navegador segura o segundo download do mesmo site até alguém permitir. O usuário
        // pediu os arquivos: permite e segue.
        if !dialogo && !permitiu && t.elapsed() > Duration::from_millis(1200) {
            permitiu = true;
            for botao in ["Allow", "Permitir"] {
                if op(&["acionar", botao])["ok"] == true {
                    break;
                }
            }
        }
        // Sem janela e sem arquivo depois de alguns segundos: o clique abriu uma prévia.
        if !dialogo && t.elapsed() > Duration::from_secs(8) {
            bail!("acionei \"{link}\", mas nenhum arquivo chegou em 8 s: deve ter aberto uma prévia; procure o botão de baixar dela");
        }
    }
    let mut arquivo = arquivo.ok_or_else(|| anyhow::anyhow!("o download de \"{link}\" não terminou em 45 s"))?;
    if let Some(dir) = pasta {
        let casa = std::env::var("HOME").unwrap_or_default();
        let dir = PathBuf::from(dir.replacen('~', &casa, 1));
        std::fs::create_dir_all(&dir)?;
        let destino = dir.join(arquivo.file_name().unwrap_or_default());
        if destino != arquivo {
            ensure!(!destino.exists(), "já existe {} e não sobrescrevi; o arquivo novo ficou em {}", destino.display(), arquivo.display());
            if std::fs::rename(&arquivo, &destino).is_err() {
                std::fs::copy(&arquivo, &destino)?;
                std::fs::remove_file(&arquivo)?;
            }
            arquivo = destino;
        }
    }
    Ok(json!({ "link": link, "arquivo": arquivo, "ms": t.elapsed().as_millis() as u64, "janela_de_salvar": dialogo }))
}

pub fn baixar(args: &[String]) -> Result<Value> {
    crate::acao::verificar_pausa()?;
    let mut a: Vec<String> = args.to_vec();
    let mut opcao = |nome: &str| a.iter().position(|x| x == nome).filter(|i| i + 1 < a.len()).map(|i| { a.remove(i); a.remove(i) });
    let (pasta, nome) = (opcao("--pasta"), opcao("--nome"));
    ensure!(!a.is_empty(), "diga o nome do link ou botão de download (um ou vários)");
    ensure!(nome.is_none() || a.len() == 1, "--nome só vale para um arquivo por vez");
    let mut feitos = Vec::new();
    for link in &a {
        match um(link, nome.as_deref(), pasta.as_deref()) {
            Ok(v) => feitos.push(v),
            Err(e) => return Ok(json!({ "ok": false, "baixados": feitos, "erro": format!("{e:#}") })),
        }
    }
    Ok(json!({ "ok": true, "baixados": feitos }))
}

#[cfg(test)]
mod testes {
    #[test]
    fn reconhece_a_janela_de_salvar() {
        assert!(super::e_dialogo_de_salvar("folio", "claude.ai wants to save"));
        assert!(super::e_dialogo_de_salvar("org.omarchy.folio-chooser", ""));
        assert!(super::e_dialogo_de_salvar("chromium", "Save File"));
        assert!(!super::e_dialogo_de_salvar("brave-browser", "Claude Code - Brave"));
        assert!(!super::e_dialogo_de_salvar("folio", "Downloads"));
    }
}
