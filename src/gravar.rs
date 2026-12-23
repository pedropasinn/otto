//! `op gravar CAMINHO "TEXTO"`: cria um arquivo de texto novo, direto, sem abrir editor.
//! Só cria: nunca substitui um arquivo que já existe (escolhe outro nome), não escreve em
//! pasta oculta, nem fora da casa do usuário, e só aceita extensões de texto comum.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

const EXTENSOES: [&str; 5] = ["txt", "md", "csv", "json", "tsv"];

/// Onde gravar, ou por que não. `casa` e `cache` entram por parâmetro para o teste.
pub fn destino(caminho: &str, casa: &Path) -> Result<PathBuf> {
    let c = caminho.trim();
    let p = if let Some(r) = c.strip_prefix("~/") { casa.join(r) } else if Path::new(c).is_absolute() { PathBuf::from(c) } else { casa.join(c) };
    ensure!(!p.components().any(|x| matches!(x, Component::ParentDir)), "caminho com `..` não vale");
    let rel = p.strip_prefix(casa).map_err(|_| anyhow::anyhow!("só gravo dentro da sua pasta pessoal"))?;
    let ensaio = rel.starts_with(".cache/operador/ensaio");
    ensure!(ensaio || !rel.components().any(|x| x.as_os_str().to_string_lossy().starts_with('.')), "não gravo em pasta nem arquivo oculto");
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    ensure!(EXTENSOES.contains(&ext.as_str()), "só gravo arquivo de texto ({})", EXTENSOES.join(", "));
    Ok(p)
}

/// Se o nome já existe, acrescenta " 2", " 3"… antes da extensão.
fn nome_livre(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let base = p.file_stem().and_then(|s| s.to_str()).unwrap_or("arquivo").to_string();
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("txt").to_string();
    (2..1000).map(|n| p.with_file_name(format!("{base} {n}.{ext}"))).find(|c| !c.exists()).unwrap_or_else(|| p.to_path_buf())
}

pub fn gravar(args: &[String]) -> Result<Value> {
    ensure!(args.len() >= 2, "use: op gravar CAMINHO \"TEXTO\" (cria um arquivo de texto novo; `\\n` quebra a linha)");
    let casa = PathBuf::from(std::env::var_os("HOME").context("sem HOME")?);
    let alvo = destino(&args[0], &casa)?;
    let texto = args[1..].join(" ").replace("\\n", "\n");
    ensure!(texto.len() <= 200_000, "texto grande demais para `op gravar`");
    let pasta = alvo.parent().context("caminho sem pasta")?;
    ensure!(pasta.is_dir(), "a pasta {} não existe", pasta.display());
    let livre = nome_livre(&alvo);
    if livre.exists() {
        bail!("não achei nome livre para {}", alvo.display());
    }
    let mut t = texto;
    if !t.ends_with('\n') {
        t.push('\n');
    }
    std::fs::write(&livre, &t)?;
    Ok(json!({ "ok": true, "arquivo": livre, "linhas": t.lines().count(), "ja_existia": livre != alvo }))
}

#[cfg(test)]
mod testes {
    use super::destino;
    use std::path::Path;

    #[test]
    fn so_grava_texto_em_lugar_visivel() {
        let casa = Path::new("/home/x");
        assert!(destino("~/Documents/lista.txt", casa).is_ok());
        assert!(destino("/home/x/.cache/operador/ensaio/a.txt", casa).is_ok());
        assert!(destino("notas/compras.md", casa).is_ok());
        for ruim in ["~/.bashrc", "~/.config/hypr/a.txt", "/etc/a.txt", "~/Documents/../.ssh/a.txt", "~/bin/roda.sh", "~/Documents/sem-extensao", "~/.local/share/applications/x.desktop"] {
            assert!(destino(ruim, casa).is_err(), "{ruim}");
        }
    }
}
