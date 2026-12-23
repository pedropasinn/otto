//! Roda frases de verdade contra a instância do Hyprland do ambiente
//! (HYPRLAND_INSTANCE_SIGNATURE + WAYLAND_DISPLAY). Feito para um Hyprland
//! aninhado de teste: recusa rodar sem VOZ_PERMITIR_EXECUTAR=1 e sempre lança
//! apps sem uwsm, para nada cair na sessão real.
//!
//!     VOZ_PERMITIR_EXECUTAR=1 HYPRLAND_INSTANCE_SIGNATURE=... WAYLAND_DISPLAY=wayland-3 \
//!         cargo run --example aninhado -- "área dois" "abre o foot"

use std::process::Command;
use std::time::Instant;

use voz_pt::{AppCatalog, Client, Desktop, Executor, Routed, Voz};

fn hyprctl_json(what: &str) -> serde_json::Value {
    let out = Command::new("hyprctl")
        .args(["-j", what])
        .output()
        .expect("hyprctl");
    serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null)
}

fn client(v: &serde_json::Value) -> Option<Client> {
    let s = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let pair = |k: &str| {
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
            .and_then(|t| t.as_array())
            .map(|t| {
                t.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        at: pair("at").unwrap_or_default(),
        size: pair("size").unwrap_or_default(),
        focus_history_id: v
            .get("focusHistoryID")
            .and_then(|x| x.as_i64())
            .unwrap_or(i64::MAX),
    })
}

fn desktop() -> Desktop {
    Desktop {
        clients: hyprctl_json("clients")
            .as_array()
            .map(|a| a.iter().filter_map(client).collect())
            .unwrap_or_default(),
        active: client(&hyprctl_json("activewindow")),
    }
}

/// Runs one command line; hyprctl must answer "ok".
fn run(argv: &[String]) -> Result<(), String> {
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let ok = out.status.success() && (argv[0] != "hyprctl" || stdout == "ok");
    if ok {
        Ok(())
    } else {
        Err(format!("{stdout} {stderr}").trim().to_owned())
    }
}

fn main() {
    if std::env::var("VOZ_PERMITIR_EXECUTAR").as_deref() != Ok("1") {
        eprintln!("recusado: defina VOZ_PERMITIR_EXECUTAR=1 e aponte para um Hyprland de teste");
        std::process::exit(2);
    }
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default();
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    eprintln!("alvo: {signature} em {display}");
    let mut voz = Voz::new(AppCatalog::load(), Executor { uwsm: false });
    for phrase in std::env::args().skip(1) {
        let t0 = Instant::now();
        let state = desktop();
        let t_state = t0.elapsed();
        let t1 = Instant::now();
        let routed = voz.route(&phrase, &state);
        let t_parse = t1.elapsed();
        let plan = match routed {
            Routed::Run(plan) | Routed::Confirmed(plan) => plan,
            other => {
                println!("{phrase:?}: {other:?}  [estado {t_state:?}, parse {t_parse:?}]");
                continue;
            }
        };
        let cmds = match voz.commands(&plan, &state) {
            Ok(cmds) => cmds,
            Err(app) => {
                println!("{phrase:?}: {app} não está aberto nem tem lançador");
                continue;
            }
        };
        let t2 = Instant::now();
        let mut log = Vec::new();
        for cmd in &cmds {
            if cmd.settle_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(cmd.settle_ms));
            }
            match run(&cmd.argv) {
                Ok(()) => log.push(format!("ok: {}", cmd.display())),
                Err(first) => match &cmd.fallback {
                    Some(fallback) => match run(fallback) {
                        Ok(()) => log.push(format!(
                            "ok (clássico): {} [lua: {first}]",
                            fallback.join(" ")
                        )),
                        Err(e) => log.push(format!("FALHOU: {} [{first} | {e}]", cmd.display())),
                    },
                    None => log.push(format!("FALHOU: {} [{first}]", cmd.display())),
                },
            }
        }
        println!(
            "{phrase:?} -> {}  [estado {t_state:?}, parse {t_parse:?}, execução {:?}]",
            plan.summary,
            t2.elapsed()
        );
        for line in log {
            println!("    {line}");
        }
    }
}
