//! A tecla de voz global.
//!
//! O modo de voz do Claude Code só escuta com o Espaço segurado dentro do terminal dele.
//! Aqui, uma tecla global do Hyprland (bind de segurar) chama `op escuta iniciar` ao apertar
//! e `op escuta parar` ao soltar. Enquanto roda, o `op` manda espaços repetidos para o
//! terminal do operador, sem tirar o foco da janela em uso. O Claude Code vê a repetição
//! como "Espaço segurado" e escuta. Testado em 21/12/2026: uma tecla mantida pressionada
//! enviada a uma janela sem foco chega como um único espaço; a repetição precisa ser gerada aqui.

use crate::acao::pasta_estado;
use crate::hypr;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Intervalo entre os espaços (a repetição de teclado costuma ser 25–40 ms).
const INTERVALO: Duration = Duration::from_millis(30);
/// Limite de segurança de uma escuta.
const MAXIMO: Duration = Duration::from_secs(90);

/// O que estava em foco quando a tecla de voz foi apertada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invocacao {
    pub id: String,
    pub quando_ms: u128,
    pub janela: Option<String>,
    pub classe: Option<String>,
    pub area: Option<String>,
}

pub fn agora_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub fn ler_invocacao() -> Option<Invocacao> {
    serde_json::from_str(&std::fs::read_to_string(pasta_estado().join("invocacao.json")).ok()?).ok()
}

/// Acha o terminal do operador: endereço em OP_JANELA_OPERADOR, ou classe/título "operador".
pub fn janela_operador() -> Result<String> {
    if let Ok(a) = std::env::var("OP_JANELA_OPERADOR") {
        return Ok(a);
    }
    hypr::janelas()?
        .into_iter()
        .find(|j| j.class == "operador" || j.title == "operador")
        .map(|j| j.address)
        .context("o terminal do operador não está aberto (janela com classe \"operador\")")
}

fn mandar(tecla: &str, janela: &str) -> Result<()> {
    mandar_com("", tecla, janela)
}

pub fn mandar_tecla(mods: &str, tecla: &str, janela: &str) -> Result<()> {
    mandar_com(mods, tecla, janela)
}

/// A sessão do Otto roda dentro de um tmux próprio, e as teclas entram por ele. Mandar a
/// tecla pela janela (`send_shortcut`) tira e devolve o foco da janela em uso a cada tecla:
/// com a tecla de falar repetindo 33 vezes por segundo, a tela do usuário piscava e a
/// seleção de texto se perdia (medido em 22/12/2026: 20 teclas, 20 perdas de foco).
const TMUX: [&str; 2] = ["-L", "otto"];

fn tecla_do_ditado() -> &'static str {
    static TECLA: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    TECLA.get_or_init(|| {
        let casa = std::env::var("HOME").unwrap_or_default();
        let tem = std::fs::read_to_string(format!("{casa}/.claude/keybindings.json")).is_ok_and(|t| t.contains("\"meta+k\"") && t.contains("voice:pushToTalk"));
        if tem && std::env::var("OP_DITADO_ESPACO").is_err() { "M-k" } else { "Space" }
    })
}

fn mandar_pelo_tmux(mods: &str, tecla: &str) -> bool {
    // Nos testes a "sessão" é uma janela de mentira; nunca digitar no Otto de verdade.
    if std::env::var("OP_JANELA_OPERADOR").is_ok() || std::env::var("OP_SEM_TMUX").is_ok() {
        return false;
    }
    let nome = match tecla {
        // A tecla do ditado. Com Alt+K ligado no Claude Code a gravação começa na primeira
        // tecla (medido em 22/12/2026: 29 ms, contra 276 ms da barra de espaço, que precisa
        // de várias repetições para ser reconhecida como "segurada").
        "space" => tecla_do_ditado().to_string(),
        "Return" => "Enter".to_string(),
        outra => outra.to_string(),
    };
    let nome = if mods.eq_ignore_ascii_case("CTRL") { format!("C-{nome}") } else if mods.is_empty() { nome } else { return false };
    Command::new("tmux")
        .args(TMUX)
        .args(["send-keys", "-t", "otto", &nome])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn mandar_com(mods: &str, tecla: &str, janela: &str) -> Result<()> {
    if mandar_pelo_tmux(mods, tecla) {
        return Ok(());
    }
    hypr::despachar(&format!(
        "hl.dsp.send_shortcut({{ mods = {}, key = {}, window = {} }})",
        hypr::lua_str(mods),
        hypr::lua_str(tecla),
        hypr::lua_str(&format!("address:{janela}"))
    ))
}

/// Pasta da sessão do Claude Code do operador (manual, permissões e gancho): `OP_SESSAO`,
/// depois `~/.local/share/operador/sessao`.
pub fn pasta_sessao() -> String {
    if let Ok(p) = std::env::var("OP_SESSAO") {
        return p;
    }
    // Onde o `instalar.sh` deixa a sessão; sem ela, a pasta de desenvolvimento do autor.
    let casa = std::env::var("HOME").unwrap_or_default();
    let dados = std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{casa}/.local/share"));
    let instalada = format!("{dados}/operador/sessao");
    if std::path::Path::new(&instalada).is_dir() { instalada } else { format!("{casa}/repo/Active/operador/sessao") }
}

fn avisar(texto: &str) {
    let _ = Command::new("notify-send").args(["-t", "2500", "Operador", texto]).status();
}

pub fn iniciar() -> Result<Value> {
    let operador = match janela_operador() {
        Ok(j) => j,
        Err(_) => {
            // Primeiro uso: abre o terminal escondido e pede para repetir.
            abrir_terminal(&pasta_sessao())?;
            avisar("Abrindo o operador. Em alguns segundos, segure a tecla de novo e fale.");
            return Ok(json!({ "ok": true, "abrindo": true }));
        }
    };
    crate::tempo::marcar("tecla_baixou", json!({}));
    let pasta = pasta_estado();
    std::fs::create_dir_all(&pasta)?;
    let pidfile = pasta.join("escuta.pid");
    // Uma escuta por vez: encerra a anterior, se ficou para trás.
    let _ = parar_processo();
    let ativa = hypr::janela_ativa()?;
    let inv = Invocacao {
        id: format!("i{}", agora_ms()),
        quando_ms: agora_ms(),
        janela: ativa.as_ref().map(|j| j.address.clone()),
        classe: ativa.as_ref().map(|j| j.class.clone()),
        area: ativa.as_ref().map(|j| j.workspace.name.clone()),
    };
    std::fs::write(pasta.join("invocacao.json"), serde_json::to_string(&inv)?)?;
    std::fs::write(&pidfile, std::process::id().to_string())?;
    crate::hud::mostrar("ouvindo", "", "");
    crate::som::abaixar();
    // Um comando direto bloqueado pelo gancho volta para a caixa de texto do Claude Code.
    // Limpa o que sobrou antes de ouvir de novo (Ctrl+U apaga a linha).
    mandar_com("CTRL", "u", &operador)?;
    let t = Instant::now();
    let mut enviados = 0u32;
    // Sai quando `op escuta parar` apagar o pidfile (ou trocar o dono).
    while t.elapsed() < MAXIMO {
        match std::fs::read_to_string(&pidfile) {
            Ok(p) if p.trim() == std::process::id().to_string() => {}
            _ => break,
        }
        mandar("space", &operador)?;
        enviados += 1;
        std::thread::sleep(INTERVALO);
    }
    let _ = std::fs::remove_file(&pidfile);
    crate::som::voltar();
    Ok(json!({ "ok": true, "invocacao": inv.id, "espacos": enviados, "ms": t.elapsed().as_millis() }))
}

fn parar_processo() -> Result<bool> {
    let pidfile = pasta_estado().join("escuta.pid");
    if !pidfile.exists() {
        return Ok(false);
    }
    std::fs::remove_file(&pidfile)?;
    Ok(true)
}

/// Ao soltar a tecla. `enviar_apos_ms`: manda Enter depois desse tempo, para frases curtas
/// que o envio automático do Claude Code não manda sozinho.
pub fn parar(enviar_apos_ms: Option<u64>) -> Result<Value> {
    let havia = parar_processo()?;
    crate::som::voltar();
    if havia {
        crate::tempo::marcar("tecla_soltou", json!({ "enviar": enviar_apos_ms.is_some() }));
    }
    if havia && !pasta_estado().join("pausa").exists() {
        crate::hud::mostrar("entendendo", "", "");
    }
    if let (true, Some(ms)) = (havia, enviar_apos_ms) {
        let operador = janela_operador()?;
        // O Claude Code só envia sozinho frases de três palavras ou mais. Para as curtas,
        // manda Enter quando a transcrição já terminou (medido: 300 ms é cedo, 450 ms basta).
        // A segunda tentativa cobre uma transcrição lenta; o gancho ignora frase repetida.
        std::thread::sleep(Duration::from_millis(ms));
        mandar("Return", &operador)?;
        crate::tempo::marcar("enter", json!({ "via": "tecla" }));
        std::thread::sleep(Duration::from_millis(550));
        mandar("Return", &operador)?;
    }
    Ok(json!({ "ok": true, "parou": havia }))
}

/// Mostra ou esconde o terminal do operador (área especial do Hyprland).
pub fn alternar_terminal() -> Result<Value> {
    hypr::despachar(r#"hl.dsp.workspace.toggle_special("operador")"#)?;
    Ok(json!({ "ok": true }))
}

/// Abre o terminal do operador na área especial, se ainda não existir.
pub fn abrir_terminal(pasta_sessao: &str) -> Result<Value> {
    if janela_operador().is_ok() {
        return Ok(json!({ "ok": true, "ja_aberto": true }));
    }
    // Sem janela não deve sobrar sessão antiga do tmux (o Claude Code continuaria vivo nela).
    let _ = Command::new("tmux").args(TMUX).arg("kill-server").stderr(std::process::Stdio::null()).status();
    let terminal = std::env::var("OP_TERMINAL").unwrap_or_else(|_| "foot".into());
    if terminal != "foot" {
        bail!("só sei abrir o operador no foot por enquanto (OP_TERMINAL={terminal})");
    }
    let st = Command::new("hyprctl")
        .args([
            "dispatch",
            &format!(
                "hl.dsp.exec_cmd({}, {{ workspace = \"special:operador silent\" }})",
                hypr::lua_str(&format!(
                    "foot -a operador -T operador -D {pasta_sessao} tmux -L otto -f /dev/null new-session -s otto 'claude --permission-mode dontAsk --model {} --effort {}' \\; set -g status off \\; set -sg escape-time 0 \\; set -g mouse off",
                    crate::hud::config()["modelo"].as_str().unwrap_or("claude-opus-5-6"),
                    crate::hud::config()["esforco"].as_str().unwrap_or("low")
                ))
            ),
        ])
        .output()?;
    let texto = String::from_utf8_lossy(&st.stdout).trim().to_string();
    if texto != "ok" {
        bail!("não consegui abrir o terminal do operador: {texto}");
    }
    Ok(json!({ "ok": true, "aberto": true }))
}

/// Fecha e reabre o terminal do operador, para aplicar modelo e esforço novos.
/// A conversa em andamento naquela sessão é encerrada.
pub fn reiniciar_terminal() -> Result<Value> {
    if let Ok(j) = janela_operador() {
        hypr::despachar(&format!("hl.dsp.window.close({{ window = {} }})", hypr::lua_str(&format!("address:{j}"))))?;
        for _ in 0..40 {
            if janela_operador().is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    abrir_terminal(&pasta_sessao())
}
