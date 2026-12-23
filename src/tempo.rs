//! Marcações de tempo de cada etapa de um pedido, em `tempos.jsonl` (uma linha por evento).
//! Serve só para medir: nada aqui muda o comportamento do Otto.
use serde_json::{json, Value};
use std::io::Write;

pub fn marcar(evento: &str, extra: Value) {
    marcar_em(crate::escuta::agora_ms() as u64, evento, extra);
}

pub fn marcar_em(ms: u64, evento: &str, extra: Value) {
    let mut linha = json!({ "ms": ms, "ev": evento });
    if let (Some(l), Some(e)) = (linha.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            l.insert(k.clone(), v.clone());
        }
    }
    let pasta = crate::acao::pasta_estado();
    let _ = std::fs::create_dir_all(&pasta);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(pasta.join("tempos.jsonl")) {
        let _ = writeln!(f, "{linha}");
    }
}
