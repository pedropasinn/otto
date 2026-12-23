//! O gancho de voz tem dez segundos para devolver o controle ao ditado. O trabalho
//! continua num processo do próprio op, com um único dono da tela e um canal local.
//! O celular fica conectado até receber o resultado, sem consultar o último HUD.
use crate::{acao::pasta_estado, codex::Cliente, hud, tempo};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn codex() -> bool {
    hud::config()["motor"] == "codex"
}

pub fn comando(args: &[String]) -> Result<Value> {
    let cfg = match args {
        [] => hud::config(),
        [nome] => hud::comando_config(&["motor".into(), nome.clone()])?,
        _ => bail!("use: op motor [claude|codex]"),
    };
    Ok(json!({"ok":true, "motor":cfg["motor"]}))
}

#[derive(Serialize, Deserialize)]
pub struct Pedido {
    pub id: String,
    pub frase: String,
    pub contexto: String,
    pub celular: bool,
}

fn pasta() -> PathBuf {
    pasta_estado().join("motor")
}

fn conectar() -> std::io::Result<UnixStream> {
    UnixStream::connect(pasta().join("op.sock"))
}

fn abrir() -> Result<UnixStream> {
    if let Ok(s) = conectar() {
        return Ok(s);
    }
    let eu = std::env::current_exe()?;
    let st = Command::new("setsid")
        .arg("-f")
        .arg(eu)
        .arg("_codex")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    ensure!(st.success(), "não consegui abrir o motor");
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(10));
        if let Ok(s) = conectar() {
            return Ok(s);
        }
    }
    bail!("o motor do Codex não abriu o canal local")
}

pub fn pedir(id: &str, frase: &str, contexto: &str, celular: bool) -> Result<String> {
    let mut s = abrir()?;
    s.set_read_timeout(Some(Duration::from_secs(if celular { 310 } else { 2 })))?;
    let p = Pedido {
        id: id.into(),
        frase: frase.into(),
        contexto: contexto.into(),
        celular,
    };
    writeln!(s, "{}", serde_json::to_string(&p)?)?;
    let mut linha = String::new();
    BufReader::new(s).read_line(&mut linha)?;
    let resposta: String = serde_json::from_str(&linha).context("perdi a conexão com o motor; confira antes de repetir")?;
    Ok(resposta)
}

pub fn interromper() {
    if let Ok(mut s) = conectar() {
        let _ = writeln!(s, "parar");
    }
}

pub fn encerrar() {
    if let Ok(mut s) = conectar() {
        let _ = writeln!(s, "encerrar");
    }
}

// Só valem para o turno em execução. Não são preferências nem um segundo freio.
static OCUPADO: AtomicBool = AtomicBool::new(false);
static INTERROMPIDO: AtomicBool = AtomicBool::new(false);

pub fn conferir(inicio: Instant) -> Result<()> {
    ensure!(!INTERROMPIDO.load(Ordering::SeqCst) && codex(), "pedido interrompido");
    crate::acao::verificar_pausa()?;
    ensure!(
        inicio.elapsed() < Duration::from_secs(300),
        "o Codex demorou demais; confira antes de repetir"
    );
    Ok(())
}

fn responder(s: &mut UnixStream, texto: &str) {
    let _ = writeln!(s, "{}", json!(texto));
}

fn receber(canal: UnixListener, fila: mpsc::Sender<(Pedido, UnixStream)>) {
    for mut s in canal.incoming().flatten() {
        let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
        let mut linha = String::new();
        if BufReader::new(&s).read_line(&mut linha).is_err() {
            continue;
        }
        match linha.trim() {
            "encerrar" => {
                INTERROMPIDO.store(true, Ordering::SeqCst);
                break;
            }
            "parar" => {
                INTERROMPIDO.store(true, Ordering::SeqCst);
                continue;
            }
            _ => {}
        }
        let Ok(p) = serde_json::from_str::<Pedido>(&linha) else { continue };
        if OCUPADO.swap(true, Ordering::SeqCst) {
            let m = "Ainda estou no pedido anterior. Repita quando eu terminar.";
            hud::mostrar("falhou", &p.frase, m);
            tempo::marcar("resposta",json!({"pedido":p.id,"motor":"codex","estado":"falhou","via":"ocupado","texto":m}));
            responder(&mut s, m);
            continue;
        }
        INTERROMPIDO.store(false, Ordering::SeqCst);
        if !p.celular {
            responder(&mut s, "(entregue ao Codex)");
        }
        if fila.send((p, s)).is_err() {
            break;
        }
    }
}

pub fn servir() -> Result<Value> {
    ensure!(codex(), "motor desligado");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(pasta())?;
    fs::set_permissions(pasta(), fs::Permissions::from_mode(0o700))?;
    let trava = fs::File::create(pasta().join("dono"))?;
    trava.try_lock().context("motor já aberto")?;
    let socket = pasta().join("op.sock");
    let _ = fs::remove_file(&socket);
    let canal = UnixListener::bind(&socket)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || receber(canal, tx));
    let mut cliente = None;
    while let Ok((p, mut s)) = rx.recv_timeout(Duration::from_secs(7200)) {
        let inicio = Instant::now();
        let resultado = atender(&mut cliente, &p, inicio);
        let (texto, via) = match resultado {
            Ok(r) => r,
            Err(e) => {
                // Uma queda nunca repete ações. O próximo pedido abre uma conversa limpa.
                cliente = None;
                (format!("✗ {e:#}"), "erro")
            }
        };
        let cancelado = INTERROMPIDO.load(Ordering::SeqCst) || !codex() || pasta_estado().join("pausa").exists();
        let resposta = if cancelado { "Pedido interrompido." } else { &texto };
        if !cancelado {
            hud::publicar("pronto", texto.clone(), !p.celular && via != "erro");
            if via == "erro" {
                hud::mostrar("falhou", &p.frase, &texto);
            }
        }
        tempo::marcar(
            "resposta",
            json!({"pedido":p.id,"motor":"codex","estado":if cancelado {"interrompido"} else {"pronto"},"via":via,"texto":resposta.chars().take(160).collect::<String>()}),
        );
        OCUPADO.store(false, Ordering::SeqCst);
        if p.celular {
            responder(&mut s, resposta);
        }
    }
    let _ = fs::remove_file(socket);
    Ok(json!({}))
}

fn atender(cliente: &mut Option<Cliente>, p: &Pedido, inicio: Instant) -> Result<(String, &'static str)> {
    conferir(inicio)?;
    let cfg = hud::config();
    let modelo = cfg["modelo_codex"].as_str().context("modelo inválido")?;
    let esforco = cfg["esforco_codex"].as_str().context("esforço inválido")?;
    tempo::marcar("codex", json!({"pedido":p.id,"modelo":modelo,"esforco":esforco}));
    if cliente.as_ref().is_none_or(|c| c.modelo != modelo || c.esforco != esforco) {
        *cliente = Some(Cliente::abrir(modelo, esforco, inicio)?);
    }
    let captura = crate::codex::capturar(p, inicio);
    cliente.as_mut().unwrap().turno(p, inicio, captura)
}
