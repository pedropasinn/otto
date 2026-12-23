//! `op voz "frase"`: comandos diretos em português, sem modelo (crate `voz-pt`).
//!
//! Cada chamada é um processo novo, então a confirmação falada passa pelo agente:
//! uma frase arriscada devolve `"tipo": "confirmar"` com a pergunta; depois do "sim"
//! do usuário, o agente chama `op voz --sim "mesma frase"`.

use crate::acao::verificar_pausa;
use anyhow::Result;
use serde_json::{Value, json};
use std::process::Command;
use std::time::{Duration, Instant};
use voz_pt::{Client, Desktop, Routed, Voz};

fn hyprctl_json(o_que: &str) -> Value {
    Command::new("hyprctl")
        .args(["-j", o_que])
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or(Value::Null)
}

fn cliente(v: &Value) -> Option<Client> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let par = |k: &str| {
        let a = v.get(k)?.as_array()?;
        Some((a.first()?.as_i64()? as i32, a.get(1)?.as_i64()? as i32))
    };
    let address = s("address");
    (!address.is_empty()).then(|| Client {
        address,
        class: s("class"),
        initial_class: s("initialClass"),
        title: s("title"),
        tags: v
            .get("tags")
            .and_then(Value::as_array)
            .map(|t| t.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        at: par("at").unwrap_or_default(),
        size: par("size").unwrap_or_default(),
        focus_history_id: v.get("focusHistoryID").and_then(Value::as_i64).unwrap_or(i64::MAX),
    })
}

fn desktop() -> Desktop {
    Desktop {
        clients: hyprctl_json("clients")
            .as_array()
            .map(|a| a.iter().filter_map(cliente).collect())
            .unwrap_or_default(),
        active: cliente(&hyprctl_json("activewindow")),
    }
}

/// Roda uma linha de comando; o `hyprctl` precisa responder "ok".
fn rodar(argv: &[String]) -> Result<(), String> {
    let out = Command::new(&argv[0]).args(&argv[1..]).output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if out.status.success() && (argv[0] != "hyprctl" || stdout == "ok") {
        Ok(())
    } else {
        Err(format!("{stdout} {stderr}").trim().to_owned())
    }
}

pub fn voz(texto: &str, sim: bool, seco: bool) -> Result<Value> {
    let t = Instant::now();
    let mut v = Voz::from_env();
    let d = desktop();
    // "Abre de novo o editor" é voltar ao que estava aberto, não pedir janela nova.
    let sem_de_novo = texto.replace(" de novo", "").replace(" novamente", "").replace(" outra vez", "");
    let texto = sem_de_novo.as_str();
    let rota = v.route(texto, &d);
    let ms_entender = t.elapsed().as_micros() as f64 / 1000.0;
    let plano = match rota {
        Routed::Run(p) | Routed::Confirmed(p) => p,
        Routed::Confirm { plan, prompt } => {
            if !sim {
                return Ok(json!({
                    "tipo": "confirmar",
                    "pergunta": prompt,
                    "como_confirmar": format!("op voz --sim {:?}", texto),
                    "ms_entender": ms_entender,
                }));
            }
            plan
        }
        Routed::Stop if seco => {
            return Ok(json!({ "tipo": "parar", "seco": true }));
        }
        Routed::Stop => {
            std::fs::create_dir_all(crate::acao::pasta_estado())?;
            std::fs::write(crate::acao::pasta_estado().join("pausa"), "o usuário disse \"para\"")?;
            return Ok(json!({ "tipo": "parar", "pausado": true, "como_retomar": "op retomar" }));
        }
        Routed::Answer(_) | Routed::Denied(_) => {
            return Ok(json!({ "tipo": "resposta", "texto": texto }));
        }
        Routed::NoMatch => return Ok(json!({ "tipo": "modelo", "texto": texto, "ms_entender": ms_entender })),
    };
    let cmds = v.commands(&plano, &d).map_err(|e| anyhow::anyhow!(e))?;
    let linhas: Vec<String> = cmds.iter().map(|c| c.argv.join(" ")).collect();
    if seco {
        // Quando o pedido é abrir ou focar um app, diz qual, para o gancho procurar antes
        // uma aba ou janela já aberta.
        let app = match &plano.command {
            voz_pt::Command::OpenApp { app, new_window } => {
                json!({ "nome": app.label, "generico": app.role, "nova_janela": new_window, "classes": app.classes })
            }
            voz_pt::Command::FocusApp(app) => {
                json!({ "nome": app.label, "generico": app.role, "nova_janela": false, "classes": app.classes })
            }
            _ => Value::Null,
        };
        let site = match &plano.command {
            voz_pt::Command::OpenSite(url) => json!(url),
            _ => Value::Null,
        };
        return Ok(json!({ "tipo": "direto", "seco": true, "comandos": linhas, "app": app, "site": site, "ms_entender": ms_entender }));
    }
    let mut passos = Vec::new();
    for c in &cmds {
        verificar_pausa()?;
        if c.settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(c.settle_ms));
        }
        let r = match rodar(&c.argv) {
            Ok(()) => Ok(()),
            Err(primeiro) => match &c.fallback {
                Some(f) => rodar(f).map_err(|e| format!("{primeiro}; alternativa: {e}")),
                None => Err(primeiro),
            },
        };
        let ok = r.is_ok();
        passos.push(json!({ "comando": c.argv.join(" "), "ok": ok, "erro": r.err() }));
        if !ok {
            break;
        }
    }
    let ok = passos.iter().all(|p| p["ok"] == true);
    Ok(json!({
        "tipo": "direto",
        "ok": ok,
        "passos": passos,
        "ms_entender": ms_entender,
        "ms_total": t.elapsed().as_millis(),
    }))
}
