//! Fotos de referência para desenhar: busca no acervo livre da Wikimedia Commons e baixa
//! algumas para o agente olhar e escolher.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::process::Command;

const AGENTE: &str = "OttoDesenho/0.1 (assistente de desktop pessoal; uma busca por pedido)";

/// `op referencia "ASSUNTO" [--n 4]`: baixa até N fotos sobre o assunto e devolve os caminhos.
pub fn buscar(args: &[String]) -> Result<Value> {
    let mut a = args.to_vec();
    let n: usize = match a.iter().position(|x| x == "--n").filter(|i| i + 1 < a.len()) {
        Some(i) => { let v = a.remove(i + 1); a.remove(i); v.parse().context("--n inválido")? }
        None => 4,
    };
    // `--url ENDEREÇO`: baixa uma imagem que você achou no navegador.
    if let Some(i) = a.iter().position(|x| x == "--url").filter(|i| i + 1 < a.len()) {
        let url = a[i + 1].clone();
        ensure!(url.starts_with("https://") || url.starts_with("http://"), "--url precisa de um endereço http(s)");
        let pasta = crate::acao::pasta_estado().join("referencias");
        std::fs::create_dir_all(&pasta)?;
        let destino = pasta.join("ref-url.jpg");
        let ok = Command::new("curl").args(["-sSL", "--max-time", "30", "--max-filesize", "30000000", "-A", AGENTE, "-o"]).arg(&destino).arg(&url).status().map(|s| s.success()).unwrap_or(false);
        ensure!(ok && std::fs::metadata(&destino).map(|m| m.len() > 5000).unwrap_or(false), "não consegui baixar essa imagem");
        let tipo = Command::new("magick").args(["identify", "-format", "%m %w %h"]).arg(&destino).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        ensure!(!tipo.trim().is_empty(), "o endereço não é uma imagem (talvez seja a página, não o arquivo)");
        return Ok(json!({ "ok": true, "fotos": [{ "arquivo": destino, "tipo": tipo.trim() }] }));
    }
    let termo = a.join(" ");
    ensure!(!termo.trim().is_empty() && termo.len() <= 120, "use: op referencia \"ASSUNTO\" (em inglês acha mais)");
    // Primeiro o Openverse (fotos de licença livre, sem cadastro); se vier vazio, a Wikimedia.
    let mut achados = openverse(&termo).unwrap_or_default();
    if achados.is_empty() {
        achados = commons(&termo).unwrap_or_default();
    }
    if achados.is_empty() {
        achados = wikipedia(&termo).unwrap_or_default();
    }
    achados.sort();
    ensure!(!achados.is_empty(), "os acervos de fotos não devolveram nada para \"{termo}\" (podem estar limitando buscas). Outro caminho: ache a foto no navegador (busca de imagens), pegue o endereço do arquivo e rode `op referencia --url ENDEREÇO`");
    let pasta = crate::acao::pasta_estado().join("referencias");
    std::fs::create_dir_all(&pasta)?;
    let mut fotos = Vec::new();
    for (_, titulo, url, l, h) in achados.into_iter().take(n.clamp(1, 8)) {
        let ext = if url.to_lowercase().ends_with(".png") { "png" } else { "jpg" };
        let destino = pasta.join(format!("ref-{}.{ext}", fotos.len() + 1));
        let ok = Command::new("curl").args(["-sS", "--max-time", "30", "-A", AGENTE, "-o"]).arg(&destino).arg(&url).status().map(|s| s.success()).unwrap_or(false);
        if ok && std::fs::metadata(&destino).map(|m| m.len() > 5000).unwrap_or(false) {
            fotos.push(json!({ "arquivo": destino, "titulo": titulo.trim_start_matches("File:"), "largura": l, "altura": h }));
        }
    }
    ensure!(!fotos.is_empty(), "achei, mas não consegui baixar nenhuma foto");
    Ok(json!({ "ok": true, "fotos": fotos, "dica": "olhe cada arquivo (Read) e escolha a de fundo mais simples e figura mais nítida" }))
}

fn commons(termo: &str) -> Result<Vec<(i64, String, String, i64, i64)>> {
    let o = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-A", AGENTE, "-G", "https://commons.wikimedia.org/w/api.php"])
        .args(["--data-urlencode", "action=query", "--data-urlencode", "format=json", "--data-urlencode", "generator=search"])
        .args(["--data-urlencode", "gsrnamespace=6", "--data-urlencode", "gsrlimit=20", "--data-urlencode", "prop=imageinfo"])
        .args(["--data-urlencode", "iiprop=url|mime|size", "--data-urlencode", "iiurlwidth=1400"])
        .args(["--data-urlencode", &format!("gsrsearch={termo} filetype:bitmap")])
        .output()
        .context("não consegui rodar o curl")?;
    ensure!(o.status.success(), "a busca falhou: {}", String::from_utf8_lossy(&o.stderr).trim());
    ensure!(!o.stdout.starts_with(b"You are making too many"), "o acervo de fotos pediu para esperar (muitas buscas seguidas); tente de novo em um minuto");
    let v: Value = serde_json::from_slice(&o.stdout).context("resposta inesperada da busca")?;
    let achados: Vec<(i64, String, String, i64, i64)> = v["query"]["pages"]
        .as_object()
        .map(|p| {
            p.values()
                .filter_map(|pg| {
                    let ii = &pg["imageinfo"][0];
                    let mime = ii["mime"].as_str()?;
                    (mime == "image/jpeg" || mime == "image/png").then_some(())?;
                    let (l, h) = (ii["width"].as_i64()?, ii["height"].as_i64()?);
                    (l >= 600 && h >= 600).then_some(())?;
                    Some((pg["index"].as_i64().unwrap_or(99), pg["title"].as_str()?.to_string(), ii["thumburl"].as_str().or(ii["url"].as_str())?.to_string(), l, h))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(achados)
}

fn openverse(termo: &str) -> Result<Vec<(i64, String, String, i64, i64)>> {
    let o = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-A", AGENTE, "-G", "https://api.openverse.org/v1/images/"])
        .args(["--data-urlencode", &format!("q={termo}"), "--data-urlencode", "page_size=12", "--data-urlencode", "category=photograph"])
        .output()
        .context("não consegui rodar o curl")?;
    let v: Value = serde_json::from_slice(&o.stdout).context("resposta inesperada da busca")?;
    Ok(v["results"]
        .as_array()
        .map(|r| {
            r.iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    let (l, h) = (f["width"].as_i64()?, f["height"].as_i64()?);
                    (l >= 500 && h >= 500 && matches!(f["filetype"].as_str(), Some("jpg" | "jpeg" | "png") | None)).then_some(())?;
                    Some((i as i64, f["title"].as_str().unwrap_or("").to_string(), f["url"].as_str()?.to_string(), l, h))
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Imagem principal dos artigos da Wikipédia que casam com o termo: acervo menor, mas costuma
/// responder quando os outros dois estão limitando.
fn wikipedia(termo: &str) -> Result<Vec<(i64, String, String, i64, i64)>> {
    let o = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-A", AGENTE, "-G", "https://en.wikipedia.org/w/api.php"])
        .args(["--data-urlencode", "action=query", "--data-urlencode", "format=json", "--data-urlencode", "generator=search"])
        .args(["--data-urlencode", "gsrlimit=8", "--data-urlencode", "prop=pageimages", "--data-urlencode", "piprop=thumbnail", "--data-urlencode", "pithumbsize=1400"])
        .args(["--data-urlencode", &format!("gsrsearch={termo}")])
        .output()
        .context("não consegui rodar o curl")?;
    let v: Value = serde_json::from_slice(&o.stdout).context("resposta inesperada da busca")?;
    Ok(v["query"]["pages"]
        .as_object()
        .map(|p| {
            p.values()
                .filter_map(|pg| {
                    let t = &pg["thumbnail"];
                    let (l, h) = (t["width"].as_i64()?, t["height"].as_i64()?);
                    (l >= 500 && h >= 400).then_some(())?;
                    Some((pg["index"].as_i64().unwrap_or(99), pg["title"].as_str()?.to_string(), t["source"].as_str()?.to_string(), l, h))
                })
                .collect()
        })
        .unwrap_or_default())
}
