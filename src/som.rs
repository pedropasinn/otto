//! Abaixa o som do computador enquanto o Otto ouve, para a voz do usuário passar por cima de
//! um vídeo alto, e devolve o volume em seguida. Mexe só nos programas que estão tocando,
//! nunca no volume geral, e guarda o que mudou para devolver mesmo depois de uma queda.
use crate::acao::pasta_estado;
use serde_json::{Value, json};
use std::process::Command;

/// Parte do volume que fica enquanto ele ouve.
const FRACAO: f64 = 0.25;

fn arquivo() -> std::path::PathBuf {
    pasta_estado().join("volume.json")
}

fn definir(indice: u64, valores: &[u64]) {
    let mut args = vec!["set-sink-input-volume".to_string(), indice.to_string()];
    args.extend(valores.iter().map(u64::to_string));
    let _ = Command::new("pactl").args(&args).status();
}

/// Os programas que estão tocando: (índice, volume de cada canal). Fica de fora o que é do
/// próprio Otto (a ponte de áudio do celular e o cancelador de eco).
fn tocando() -> Vec<(u64, Vec<u64>)> {
    let Ok(o) = Command::new("pactl").args(["-f", "json", "list", "sink-inputs"]).output() else { return Vec::new() };
    let Ok(Value::Array(lista)) = serde_json::from_slice::<Value>(&o.stdout) else { return Vec::new() };
    let mut r = Vec::new();
    for e in lista {
        if e["corked"] == true || e["mute"] == true {
            continue;
        }
        let p = &e["properties"];
        let dono = format!("{} {} {}", p["application.name"].as_str().unwrap_or(""), p["node.name"].as_str().unwrap_or(""), p["media.name"].as_str().unwrap_or("")).to_lowercase();
        if dono.contains("otto") || dono.contains("echo-cancel") || dono.contains("echo cancel") {
            continue;
        }
        let Some(i) = e["index"].as_u64() else { continue };
        let canais: Vec<u64> = e["volume"].as_object().map(|c| c.values().filter_map(|c| c["value"].as_u64()).collect()).unwrap_or_default();
        if canais.is_empty() || canais.iter().all(|v| *v == 0) {
            continue;
        }
        r.push((i, canais));
    }
    r
}

pub fn abaixar() {
    if std::env::var("OP_SEM_ABAIXAR").is_ok() || arquivo().exists() {
        return;
    }
    let mexidos: Vec<Value> = tocando()
        .into_iter()
        .map(|(i, canais)| {
            let baixo: Vec<u64> = canais.iter().map(|v| (*v as f64 * FRACAO) as u64).collect();
            json!({ "indice": i, "antes": canais, "baixo": baixo })
        })
        .collect();
    if mexidos.is_empty() {
        return;
    }
    // Grava antes de mexer: se o processo morrer no meio, o próximo `voltar` conserta.
    if std::fs::write(arquivo(), Value::Array(mexidos.clone()).to_string()).is_err() {
        return;
    }
    for m in &mexidos {
        definir(m["indice"].as_u64().unwrap_or(0), &numeros(&m["baixo"]));
    }
}

fn numeros(v: &Value) -> Vec<u64> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

pub fn voltar() {
    let Ok(t) = std::fs::read_to_string(arquivo()) else { return };
    let _ = std::fs::remove_file(arquivo());
    let Ok(Value::Array(lista)) = serde_json::from_str::<Value>(&t) else { return };
    let agora = tocando();
    for m in lista {
        let Some(i) = m["indice"].as_u64() else { continue };
        // Só devolve se o volume ainda é o que o Otto pôs: se o usuário mexeu no meio, vale o dele.
        match agora.iter().find(|(j, _)| *j == i) {
            Some((_, canais)) if *canais == numeros(&m["baixo"]) => definir(i, &numeros(&m["antes"])),
            _ => {}
        }
    }
}
