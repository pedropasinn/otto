//! Marcas na tela: o Otto aponta o que está fazendo. O `op` grava as formas em
//! `marcas.json`; o plugin da barra desenha numa camada transparente por cima de tudo, que
//! não recebe clique nem teclado. Somem sozinhas.

use crate::acao::pasta_estado;
use crate::escuta::agora_ms;
use anyhow::{Result, bail};
use serde_json::{Value, json};

fn caminho() -> std::path::PathBuf {
    pasta_estado().join("marcas.json")
}

fn gravar(marcas: Value) {
    let _ = std::fs::create_dir_all(pasta_estado());
    let v = json!({ "quando_ms": agora_ms() as u64, "marcas": marcas });
    // Escrita direta, sem renomear: o plugin vigia este arquivo e perde a vigia se ele for trocado.
    let _ = std::fs::write(caminho(), v.to_string());
}

pub fn caixa(monitor: &str, x: i64, y: i64, l: i64, a: i64, ms: u64) {
    gravar(json!([{ "tipo": "caixa", "monitor": monitor, "x": x, "y": y, "l": l, "a": a, "ms": ms.clamp(500, 20_000) }]));
}

pub fn limpar() {
    gravar(json!([]));
}

/// Antes de capturar a tela: tira as marcas, para o modelo não ver o próprio desenho.
pub fn limpar_para_captura() {
    let ativa = std::fs::read_to_string(caminho())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| {
            let idade = (agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0));
            v["marcas"].as_array().is_some_and(|m| m.iter().any(|x| idade < x["ms"].as_u64().unwrap_or(0) + 500))
        });
    if ativa {
        limpar();
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

/// `op marcar texto TRECHO | caixa X Y L A | ponto X Y | limpar`, com `--segundos N`.
pub fn comando(args: &[String], monitor: &str, largura: i64, altura: i64, janela: Option<&str>) -> Result<Value> {
    let mut r = args.to_vec();
    let ms = match r.iter().position(|a| a == "--segundos") {
        Some(i) if i + 1 < r.len() => {
            let v: f64 = r.remove(i + 1).parse().unwrap_or(4.0);
            r.remove(i);
            (v * 1000.0) as u64
        }
        _ => 4000,
    };
    let n = |i: usize| -> Result<i64> { r.get(i).and_then(|v| v.parse().ok()).ok_or_else(|| anyhow::anyhow!("faltam coordenadas")) };
    match r.first().map(String::as_str) {
        Some("limpar") => {
            limpar();
            Ok(json!({ "ok": true }))
        }
        Some("ponto") => {
            let (x, y) = (n(1)?, n(2)?);
            if x < 0 || y < 0 || x >= largura || y >= altura {
                bail!("ponto fora da tela");
            }
            gravar(json!([{ "tipo": "anel", "monitor": monitor, "x": x, "y": y, "l": 0, "a": 0, "ms": ms.clamp(500, 20_000) }]));
            Ok(json!({ "ok": true }))
        }
        Some("caixa") => {
            let (x, y, l, a) = (n(1)?, n(2)?, n(3)?, n(4)?);
            if x < 0 || y < 0 || l < 4 || a < 4 || x + l > largura || y + a > altura {
                bail!("caixa fora da tela {largura}x{altura}");
            }
            caixa(monitor, x, y, l, a, ms);
            Ok(json!({ "ok": true }))
        }
        Some("texto") => {
            let trecho = r[1..].join(" ");
            let (m, x, y, l, a) = crate::elementos::caixa_de_texto(janela, &trecho)?;
            caixa(&m, x, y, l, a, ms);
            Ok(json!({ "ok": true, "marcado": { "x": x, "y": y, "largura": l, "altura": a }, "nota": "circulado na tela por alguns segundos; some sozinho" }))
        }
        _ => bail!("use: op marcar texto \"TRECHO\" | caixa X Y L A | ponto X Y | limpar"),
    }
}
