//! `op serve`: a porta do Otto para o celular. Só escuta no endereço do Tailscale (rede
//! privada do usuário) e só atende quem traz o código que está no endereço da página.
//!
//! O celular é um controle remoto fino: manda um pedido em texto ou vira o microfone do
//! Otto, vê a conversa (a de agora e as passadas), acompanha e cria tentáculos, abre os
//! arquivos que o Otto anexou (`op anexar`) e para tudo. O pedido passa pelo mesmo gancho
//! da voz. A página é a mesma no navegador e no aplicativo (`android/`), que só a embrulha.

use std::os::unix::process::ExitStatusExt;
use crate::acao::pasta_estado;
use crate::escuta;
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

const PAGINA: &str = include_str!("celular.html");
const FONTE: &[u8] = include_bytes!("figtree.woff2");
const ICONE: &str = include_str!("../marca/otto-icone.svg");
const MAX_PEDIDO: usize = 4000;
/// A página só carrega o que vem deste servidor e não pode ser embutida em outra.
const POLITICA_PAGINA: &str = "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; media-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nCache-Control: no-store\r\n";
const SEM_GUARDAR: &str = "Cache-Control: no-store\r\n";

fn caminho_codigo() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(base).join("operador/celular.codigo")
}

fn codigo() -> Result<String> {
    let p = caminho_codigo();
    if let Ok(c) = std::fs::read_to_string(&p) {
        let c = c.trim().to_string();
        if c.len() >= 24 {
            return Ok(c);
        }
    }
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    let c: String = b.iter().map(|x| format!("{x:02x}")).collect();
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(&p, &c)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
    Ok(c)
}

fn ip_tailscale() -> Result<String> {
    let o = Command::new("tailscale").args(["ip", "-4"]).output().context("não achei o tailscale")?;
    let ip = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").trim().to_string();
    ensure!(o.status.success() && ip.starts_with("100."), "o Tailscale não está ligado; o celular só fala com o Otto por ele");
    Ok(ip)
}

/// Compara sem parar no primeiro caractere diferente.
fn igual(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn tela_bloqueada() -> bool {
    Command::new("loginctl")
        .args(["show-session", "auto", "-p", "LockedHint", "--value"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "yes")
}

/// Atende um pedido do celular com um Otto sem tela: um `claude -p` na pasta da sessão, com
/// o mesmo manual, o mesmo gancho (comando direto continua direto) e o mesmo porteiro.
/// A conversa do celular é própria e continua entre pedidos próximos.
///
/// Não dá para colar o pedido no terminal do Otto da mesa: ele fica escondido, e no Wayland
/// só a janela em foco recebe área de transferência (testado em 21/12/2026).
fn atender_pedido(texto: String) {
    let antes = escuta::agora_ms() as u64;
    let estado = |rodando: bool, resposta: &str| {
        let v = json!({ "rodando": rodando, "pedido": texto, "resposta": resposta, "inicio_ms": antes, "quando_ms": escuta::agora_ms() as u64 });
        let _ = std::fs::write(pasta_estado().join("celular.json"), v.to_string());
    };
    estado(true, "");
    let aviso = if tela_bloqueada() { " (a tela do computador está bloqueada: não dá para ver nem agir nela; tentáculos funcionam)" } else { "" };
    let cfg = crate::hud::config();
    if cfg["motor"] == "codex" {
        let pedido = format!("[do celular{aviso}] {texto}");
        let resposta = crate::gancho::celular(&pedido).unwrap_or_else(|e| format!("✗ {e:#}"));
        estado(false, &resposta);
        return;
    }
    let caminho_sessao = pasta_estado().join("celular.sessao");
    // Retoma a conversa do celular se o último pedido foi há menos de duas horas.
    let anterior = std::fs::metadata(&caminho_sessao)
        .ok()
        .and_then(|m| m.modified().ok())
        .filter(|t| t.elapsed().is_ok_and(|d| d < Duration::from_secs(7200)))
        .and_then(|_| std::fs::read_to_string(&caminho_sessao).ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    // Teto de dez minutos: sem ele um pedido preso deixava o celular em "rodando" até alguém
    // reiniciar o serviço.
    let mut c = Command::new("timeout");
    c.current_dir(escuta::pasta_sessao())
        .args(["-k", "10", "600"])
        .arg(crate::tentaculo::claude())
        .args(["-p", &format!("[do celular{aviso}] {texto}"), "--permission-mode", "dontAsk", "--output-format", "json"])
        .args(["--model", cfg["modelo"].as_str().unwrap_or("claude-opus-5-6"), "--effort", cfg["esforco"].as_str().unwrap_or("low")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(s) = &anterior {
        c.args(["--resume", s]);
    }
    let saida = c.spawn().and_then(|filho| {
        // O "Parar" do celular precisa saber quem matar.
        let _ = std::fs::write(pasta_estado().join("celular.pid"), filho.id().to_string());
        filho.wait_with_output()
    });
    let _ = std::fs::remove_file(pasta_estado().join("celular.pid"));
    let resposta = match saida {
        Ok(o) if o.status.code() == Some(124) => "✗ passou de dez minutos e eu interrompi. Para trabalho longo, peça um tentáculo.".to_string(),
        Ok(o) if o.status.signal().is_some() || o.status.code() == Some(143) => "parado".to_string(),
        Ok(o) => {
            let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
            if let Some(s) = v["session_id"].as_str() {
                let _ = std::fs::write(&caminho_sessao, s);
            }
            let r = v["result"].as_str().unwrap_or("").trim().to_string();
            // Comando direto barrado pelo gancho: o Claude Code devolve "… operation blocked by
            // hook: TEXTO". Para o usuário só interessa o texto.
            let r = match r.split_once("blocked by hook:") {
                Some((_, depois)) => depois.trim().trim_matches(['[', ']']).trim().to_string(),
                None => r,
            };
            if !r.is_empty() {
                r
            } else {
                // Comando direto: o gancho executou e barrou o modelo; o resultado está no aviso.
                let hud = ler_json("hud.json");
                if hud["quando_ms"].as_u64().unwrap_or(0) >= antes { hud["texto"].as_str().unwrap_or("feito").to_string() } else { "não obtive resposta".into() }
            }
        }
        Err(e) => format!("não consegui chamar o Otto: {e}"),
    };
    estado(false, &resposta);
}

// ---- Voz pelo celular: o telefone vira o microfone do Otto ----
//
// A página manda o som do microfone do celular em pedaços (PCM 16 kHz). Aqui ele é tocado
// num dispositivo virtual que vira, só enquanto o botão está apertado, o microfone padrão
// do computador. O resto é igual à tecla 8: `op escuta iniciar` abre o ditado do Claude Code
// na sessão do Otto e `op escuta parar --enviar` solta e envia.

const SAIDA_VOZ: &str = "otto_celular";

struct Voz {
    tocador: std::process::Child,
    entrada: std::process::ChildStdin,
    ultimo: std::time::Instant,
}

static VOZ: std::sync::Mutex<Option<Voz>> = std::sync::Mutex::new(None);

fn pactl(args: &[&str]) -> String {
    Command::new("pactl").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Microfone que o usuário escolheu como padrão, lido do PipeWire. (`pactl get-default-source`
/// não serve: com o dispositivo virtual no lugar ele devolve outro nome; medido em 21/12/2026.)
/// None = nenhum escolhido, o sistema decide sozinho.
fn mic_configurado() -> Option<String> {
    let o = Command::new("pw-metadata").args(["-n", "default", "0", "default.configured.audio.source"]).output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout);
    let json = t.lines().find(|l| l.contains("default.configured.audio.source"))?.split("value:'").nth(1)?.split('\'').next()?;
    serde_json::from_str::<Value>(json).ok()?["name"].as_str().map(str::to_string)
}

fn eh_virtual(nome: &str) -> bool {
    nome == SAIDA_VOZ || nome.strip_suffix(".monitor") == Some(SAIDA_VOZ)
}

/// Devolve o microfone de verdade ao sistema. Também roda ao subir o `op serve`, para o
/// caso de ele ter caído com o celular no lugar do microfone.
fn devolver_microfone() {
    let guardado = pasta_estado().join("microfone-antes.txt");
    let antes = std::fs::read_to_string(&guardado).ok().map(|t| t.trim().to_string());
    if mic_configurado().is_some_and(|m| eh_virtual(&m)) {
        match antes.as_deref() {
            Some(a) if !a.is_empty() && !eh_virtual(a) => {
                pactl(&["set-default-source", a]);
            }
            // Não havia escolha antes: apaga a nossa e o sistema volta a decidir.
            _ => {
                let _ = Command::new("pw-metadata").args(["-n", "default", "-d", "0", "default.configured.audio.source"]).output();
            }
        }
    }
    let _ = std::fs::remove_file(guardado);
}

/// O próprio `op`, para chamar de dentro do servidor. O servidor fica dias no ar e o binário
/// é trocado a cada compilação: o caminho do processo passa a terminar em " (deleted)" e
/// não abre mais (foi o que prendeu o microfone em 21/12/2026). Vale o caminho sem isso.
fn eu() -> std::path::PathBuf {
    let p = std::env::current_exe().unwrap_or_else(|_| "op".into());
    match p.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(limpo) => limpo.into(),
        None => p,
    }
}

fn op(args: &[&str]) -> Result<std::process::Child> {
    Ok(Command::new(eu()).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?)
}

fn voz_iniciar() -> Result<()> {
    // Pausado ou no mudo a voz entra do mesmo jeito: é por ela que o usuário diz "retoma".
    ensure!(!tela_bloqueada(), "a tela do computador está bloqueada; a voz precisa dela aberta");
    crate::tempo::marcar("celular_voz", json!({}));
    let mut voz = VOZ.lock().unwrap();
    ensure!(voz.is_none(), "já estou ouvindo");
    if !pactl(&["list", "short", "sinks"]).lines().any(|l| l.split('\t').nth(1) == Some(SAIDA_VOZ)) {
        pactl(&["load-module", "module-null-sink", &format!("sink_name={SAIDA_VOZ}"), "sink_properties=device.description=Otto-celular"]);
        std::thread::sleep(Duration::from_millis(900));
    }
    let antes = mic_configurado().unwrap_or_default();
    if !eh_virtual(&antes) {
        std::fs::write(pasta_estado().join("microfone-antes.txt"), &antes)?;
    }
    pactl(&["set-default-source", &format!("{SAIDA_VOZ}.monitor")]);
    let mut tocador = Command::new("pw-cat")
        .args(["--playback", "--raw", "--rate", "16000", "--channels", "1", "--format", "s16", "--latency", "40ms", "--target", SAIDA_VOZ, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("não consegui abrir o áudio (pw-cat)")?;
    let entrada = tocador.stdin.take().context("sem entrada de áudio")?;
    *voz = Some(Voz { tocador, entrada, ultimo: std::time::Instant::now() });
    drop(voz);
    match op(&["escuta", "iniciar"]) {
        Ok(mut escuta) => {
            std::thread::spawn(move || {
                let _ = escuta.wait();
            });
        }
        Err(e) => {
            // Não abriu a escuta: desfaz tudo, senão o microfone do computador fica trocado.
            if let Some(mut v) = VOZ.lock().unwrap().take() {
                let _ = v.tocador.kill();
                let _ = v.tocador.wait();
            }
            devolver_microfone();
            return Err(e.context("não consegui abrir a escuta do Otto"));
        }
    }
    // Vigia: se o celular sumir no meio (rede caiu, página fechou), solta sem enviar.
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let parado = match VOZ.lock().unwrap().as_ref() {
                None => return,
                Some(v) => v.ultimo.elapsed() > Duration::from_millis(2500),
            };
            if parado {
                let _ = voz_soltar(false);
                return;
            }
        }
    });
    Ok(())
}

fn voz_audio(pcm: &[u8]) -> Result<()> {
    let mut voz = VOZ.lock().unwrap();
    let v = voz.as_mut().context("a escuta não está aberta")?;
    v.entrada.write_all(pcm)?;
    v.ultimo = std::time::Instant::now();
    Ok(())
}

fn voz_soltar(enviar: bool) -> Result<()> {
    let Some(mut v) = VOZ.lock().unwrap().take() else { return Ok(()) };
    let fim = if enviar { op(&["escuta", "parar", "--enviar", "450"]) } else { op(&["escuta", "parar"]) };
    // O ditado ainda lê o microfone por um instante depois de soltar: mantém o som até lá.
    std::thread::spawn(move || {
        let _ = v.entrada.write_all(&[0u8; 16000]);
        // Mesmo se o `op` não abrir, o microfone do computador volta.
        if let Ok(mut f) = fim {
            let _ = f.wait();
        }
        if !enviar {
            crate::hud::mostrar("livre", "", "");
        }
        std::thread::sleep(Duration::from_millis(300));
        drop(v.entrada);
        let _ = v.tocador.kill();
        let _ = v.tocador.wait();
        if VOZ.lock().unwrap().is_none() {
            devolver_microfone();
        }
    });
    Ok(())
}

/// Mata o `claude -p` do pedido em curso (conferindo que o processo é mesmo ele) e libera o
/// celular para o próximo pedido.
fn parar_pedido_do_celular() {
    if let Some(pid) = std::fs::read_to_string(pasta_estado().join("celular.pid")).ok().and_then(|t| t.trim().parse::<u32>().ok()) {
        let e_ele = std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| {
            let c = String::from_utf8_lossy(&c).replace('\0', " ");
            c.starts_with("timeout ") && c.contains("[do celular")
        });
        if e_ele {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
    }
    liberar_celular("parado");
}

/// Tira o "rodando" de um pedido que não vai mais responder.
fn liberar_celular(resposta: &str) {
    let mut v = ler_json("celular.json");
    if v["rodando"] == true {
        v["rodando"] = json!(false);
        v["resposta"] = json!(resposta);
        v["quando_ms"] = json!(escuta::agora_ms() as u64);
        let _ = std::fs::write(pasta_estado().join("celular.json"), v.to_string());
    }
}

fn pedir(corpo: &str) -> Result<()> {
    let texto = corpo.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!texto.is_empty(), "pedido vazio");
    ensure!(texto.chars().count() <= MAX_PEDIDO, "pedido longo demais");
    ensure!(!texto.starts_with('/'), "pedido não pode começar com barra");
    let atual = ler_json("celular.json");
    let recente = (escuta::agora_ms() as u64).saturating_sub(atual["quando_ms"].as_u64().unwrap_or(0)) < 600_000;
    ensure!(!(atual["rodando"] == true && recente), "ainda estou no pedido anterior; espere a resposta ou toque em Parar");
    std::thread::spawn(move || atender_pedido(texto));
    Ok(())
}

fn ler_json(nome: &str) -> Value {
    std::fs::read_to_string(pasta_estado().join(nome)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// Um pedido do usuário e tudo o que o Otto fez e disse até o pedido seguinte.
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
struct Troca {
    quando_ms: u64,
    pedido: String,
    /// Resultado de comando direto ("✓ aba WhatsApp"), quando o pedido não foi ao modelo.
    direto: String,
    /// Frases curtas do que o Otto fez (as últimas), e quantos passos foram ao todo.
    passos: Vec<String>,
    n_passos: usize,
    resposta: String,
    fim_ms: u64,
}

/// Agrupa as linhas do histórico em trocas, da mais antiga à mais nova.
fn trocas(linhas: &str) -> Vec<Troca> {
    // As linhas antigas só têm o texto cortado em 200 caracteres: as reticências avisam.
    let campo = |v: &Value, curto: &str, inteiro: &str| match (v[inteiro].as_str(), v[curto].as_str().unwrap_or("")) {
        (Some(t), _) => t.to_string(),
        (None, c) if c.chars().count() >= 200 => format!("{c}…"),
        (None, c) => c.to_string(),
    };
    let mut v: Vec<Troca> = Vec::new();
    for e in linhas.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let quando = e["quando_ms"].as_u64().unwrap_or(0);
        if e["quem"] == "voce" {
            let r = campo(&e, "resultado", "resultado_inteiro");
            let direto = if r.starts_with("(foi para") { String::new() } else { r };
            v.push(Troca { quando_ms: quando, pedido: campo(&e, "frase", "frase_inteira"), direto, fim_ms: quando, ..Default::default() });
            continue;
        }
        if v.is_empty() {
            v.push(Troca { quando_ms: quando, fim_ms: quando, ..Default::default() });
        }
        let t = v.last_mut().unwrap();
        t.fim_ms = quando;
        match e["frase"].as_str().unwrap_or("") {
            "(comando)" => {
                t.n_passos += 1;
                let f = crate::hud::frase_do_comando(e["resultado"].as_str().unwrap_or(""));
                if t.passos.last() != Some(&f) {
                    t.passos.push(f);
                    if t.passos.len() > 12 {
                        t.passos.remove(0);
                    }
                }
            }
            "(resposta)" => {
                if !t.resposta.is_empty() {
                    t.resposta += "\n\n";
                }
                t.resposta += &campo(&e, "resultado", "resultado_inteiro");
            }
            _ => {}
        }
    }
    v
}

/// O histórico inteiro, ou só o fim dele (para o estado, pedido a cada dois segundos).
fn ler_historico(so_o_fim: bool) -> String {
    const FIM: u64 = 256 * 1024;
    let caminho = pasta_estado().join("historico.jsonl");
    let Ok(mut f) = std::fs::File::open(&caminho) else { return String::new() };
    let tamanho = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut bytes = Vec::new();
    if so_o_fim && tamanho > FIM {
        use std::io::{Seek, SeekFrom};
        let _ = f.seek(SeekFrom::Start(tamanho - FIM));
        let _ = f.read_to_end(&mut bytes);
        // A primeira linha veio cortada.
        let corte = bytes.iter().position(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0);
        bytes.drain(..corte);
    } else {
        let _ = f.read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).to_string()
}

/// Conversas passadas, em páginas: as `limite` trocas anteriores a `antes`, da mais nova à
/// mais antiga. O celular agrupa por dia.
fn pagina_do_historico(todas: &[Troca], antes: u64, limite: usize) -> Value {
    let ate: Vec<&Troca> = todas.iter().filter(|t| t.quando_ms < antes).collect();
    let inicio = ate.len().saturating_sub(limite.clamp(1, 100));
    let pagina: Vec<&Troca> = ate[inicio..].iter().rev().copied().collect();
    json!({ "ok": true, "mais": inicio > 0, "antes": pagina.last().map(|t| t.quando_ms), "trocas": pagina })
}

fn estado() -> Value {
    let conversa = trocas(&ler_historico(true));
    let recentes = &conversa[conversa.len().saturating_sub(12)..];
    let tent: Vec<Value> = crate::tentaculo::todos().iter().take(40).map(crate::tentaculo::resumo_json).collect();
    let anexos: Vec<crate::anexo::Anexo> = crate::anexo::listar().into_iter().take(40).collect();
    json!({
        "agora_ms": escuta::agora_ms() as u64,
        "hud": ler_json("hud.json"),
        "celular": ler_json("celular.json"),
        "previa": crate::envio::pendente().map(|p| json!({ "para": p.para, "texto": p.texto })),
        "pausado": pasta_estado().join("pausa").exists(),
        "ouvindo_sempre": crate::sessao::ativa(),
        "bloqueada": tela_bloqueada(),
        "tentaculos": tent,
        "avisos": crate::tentaculo::avisos_novos(),
        "conversa": recentes,
        "anexos": anexos,
    })
}

/// Valor de `chave` na consulta do endereço (`a=1&b=2`). Só para números e identificadores:
/// não desfaz `%XX`.
fn consulta<'a>(q: &'a str, chave: &str) -> Option<&'a str> {
    q.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == chave).map(|(_, v)| v)
}

/// Rotas dos tentáculos que recebem JSON: criar, dizer, parar e ler um arquivo de texto.
fn tentaculo_pelo_celular(rota: &str, corpo: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(corpo).context("pedido ilegível")?;
    let texto = |chave: &str, max: usize| -> Result<String> {
        let t = v[chave].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(!t.is_empty(), "falta {chave}");
        ensure!(t.chars().count() <= max, "{chave} longo demais");
        // Nada que o `op tentaculo` possa ler como opção.
        ensure!(!t.starts_with('-'), "{chave} não pode começar com hífen");
        Ok(t)
    };
    let id = || -> Result<String> {
        let id = v["id"].as_str().unwrap_or("").to_string();
        ensure!(crate::tentaculo::id_valido(&id), "tentáculo inválido");
        Ok(id)
    };
    match rota {
        "tentaculo/novo" => crate::tentaculo::comando(&["novo".into(), texto("nome", 60)?, texto("tarefa", MAX_PEDIDO)?]),
        "tentaculo/dizer" => crate::tentaculo::comando(&["dizer".into(), id()?, texto("texto", MAX_PEDIDO)?]),
        "tentaculo/parar" => crate::tentaculo::comando(&["parar".into(), id()?]),
        _ => {
            let t = crate::tentaculo::arquivo(&id()?, v["nome"].as_str().unwrap_or(""))?;
            Ok(json!({ "ok": true, "texto": t }))
        }
    }
}

fn responder(s: &mut TcpStream, status: &str, tipo: &str, corpo: &[u8]) {
    responder_com(s, status, tipo, SEM_GUARDAR, corpo)
}

/// `extra`: linhas de cabeçalho a mais (guarda em cache, política de conteúdo), cada uma com `\r\n`.
fn responder_com(s: &mut TcpStream, status: &str, tipo: &str, extra: &str, corpo: &[u8]) {
    let cab = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\n{extra}X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        corpo.len()
    );
    let _ = s.write_all(cab.as_bytes());
    let _ = s.write_all(corpo);
}

fn atender(mut s: TcpStream, codigo: &str) -> Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(8)))?;
    s.set_write_timeout(Some(Duration::from_secs(8)))?;
    let mut leitor = BufReader::new(s.try_clone()?);
    use std::io::Read;
    let mut linha = String::new();
    (&mut leitor).take(8192).read_line(&mut linha)?;
    ensure!(linha.ends_with('\n'), "linha de pedido longa demais");
    let mut p = linha.split_whitespace();
    let (metodo, caminho) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
    let mut tamanho = 0usize;
    // No máximo 64 cabeçalhos de 8 KiB: sem isso uma conexão podia mandar uma linha sem fim.
    for n in 0.. {
        ensure!(n < 64, "cabeçalhos demais");
        let mut h = String::new();
        if (&mut leitor).take(8192).read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        ensure!(h.ends_with('\n'), "cabeçalho longo demais");
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                tamanho = v.trim().parse().unwrap_or(0);
            }
        }
    }
    // Endereço: /CÓDIGO/rota. Sem o código certo, a resposta não diz nada.
    let mut partes = caminho.trim_start_matches('/').splitn(2, '/');
    let (dado, rota) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
    if !igual(dado, codigo) {
        std::thread::sleep(Duration::from_millis(400));
        responder(&mut s, "404 Not Found", "text/plain", b"");
        return Ok(());
    }
    let (rota, pergunta) = rota.split_once('?').unwrap_or((rota, ""));
    let json_ou_erro = |r: Result<Value>| match r {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "erro": format!("{e:#}") }),
    };
    match (metodo.as_str(), rota) {
        ("GET", "") => responder_com(&mut s, "200 OK", "text/html; charset=utf-8", POLITICA_PAGINA, PAGINA.as_bytes()),
        ("GET", "estado") => responder(&mut s, "200 OK", "application/json", estado().to_string().as_bytes()),
        ("GET", "fonte.woff2") => responder_com(&mut s, "200 OK", "font/woff2", "Cache-Control: private, max-age=31536000, immutable\r\n", FONTE),
        ("GET", "icone.svg") => responder_com(&mut s, "200 OK", "image/svg+xml", "Cache-Control: private, max-age=86400\r\n", ICONE.as_bytes()),
        ("GET", "historico") => {
            let antes = consulta(pergunta, "antes").and_then(|n| n.parse().ok()).unwrap_or(u64::MAX);
            let limite = consulta(pergunta, "limite").and_then(|n| n.parse().ok()).unwrap_or(40);
            let v = pagina_do_historico(&trocas(&ler_historico(false)), antes, limite);
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        ("GET", "tentaculo") => {
            let v = json_ou_erro(crate::tentaculo::detalhe(consulta(pergunta, "id").unwrap_or("")));
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        ("POST", "tentaculo/novo") | ("POST", "tentaculo/dizer") | ("POST", "tentaculo/parar") | ("POST", "tentaculo/arquivo") => {
            if tamanho > MAX_PEDIDO * 4 + 1024 {
                responder(&mut s, "413 Payload Too Large", "application/json", br#"{"ok":false,"erro":"pedido longo demais"}"#);
                return Ok(());
            }
            let mut corpo = vec![0u8; tamanho];
            leitor.read_exact(&mut corpo)?;
            let v = json_ou_erro(tentaculo_pelo_celular(rota, &corpo));
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        ("GET", "anexos") => {
            let v = json!({ "ok": true, "anexos": crate::anexo::listar() });
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        // Anexo: só pelo identificador de um arquivo registrado com `op anexar`.
        ("GET", r) if r.starts_with("anexo/") => match crate::anexo::abrir(&r["anexo/".len()..]) {
            Ok((a, bytes)) => {
                let extra = format!(
                    "Content-Disposition: inline; filename=\"otto-{}.{}\"\r\nContent-Security-Policy: sandbox; default-src 'none'\r\nCache-Control: private, max-age=86400\r\n",
                    a.id, a.tipo
                );
                responder_com(&mut s, "200 OK", crate::anexo::mime(&a.tipo), &extra, &bytes);
            }
            Err(_) => responder(&mut s, "404 Not Found", "text/plain", b""),
        },
        ("POST", "voz/iniciar") | ("POST", "voz/soltar") | ("POST", "voz/cancelar") | ("POST", "voz/audio") => {
            if tamanho > 256 * 1024 {
                responder(&mut s, "413 Payload Too Large", "application/json", br#"{"ok":false,"erro":"audio grande demais"}"#);
                return Ok(());
            }
            let mut corpo = vec![0u8; tamanho];
            leitor.read_exact(&mut corpo)?;
            let r = match rota {
                "voz/iniciar" => voz_iniciar(),
                "voz/audio" => voz_audio(&corpo),
                "voz/soltar" => voz_soltar(true),
                _ => voz_soltar(false),
            };
            let v = match r {
                Ok(()) => json!({ "ok": true }),
                Err(e) => json!({ "ok": false, "erro": format!("{e:#}") }),
            };
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        ("POST", "pedido") | ("POST", "parar") => {
            if tamanho > MAX_PEDIDO * 4 + 64 {
                responder(&mut s, "413 Payload Too Large", "application/json", br#"{"ok":false,"erro":"pedido longo demais"}"#);
                return Ok(());
            }
            let mut corpo = vec![0u8; tamanho];
            leitor.read_exact(&mut corpo)?;
            let r = if rota == "parar" {
                std::fs::write(pasta_estado().join("pausa"), "parada pedida pelo celular")?;
                crate::motor::interromper();
                parar_pedido_do_celular();
                crate::hud::mostrar("pausado", "", "");
                let _ = crate::sessao::parar();
                let _ = voz_soltar(false);
                Ok(())
            } else {
                pedir(&String::from_utf8_lossy(&corpo))
            };
            let v = match r {
                Ok(()) => json!({ "ok": true }),
                Err(e) => json!({ "ok": false, "erro": format!("{e:#}") }),
            };
            responder(&mut s, "200 OK", "application/json", v.to_string().as_bytes());
        }
        _ => responder(&mut s, "404 Not Found", "text/plain", b""),
    }
    Ok(())
}

pub fn comando(args: &[String]) -> Result<Value> {
    // `op serve --vigiar`: mantém o serviço de pé. Se ele cair (ou o Tailscale demorar), sobe
    // de novo sozinho; é assim que o login o inicia.
    if args.iter().any(|a| a == "--vigiar") {
        let resto: Vec<&String> = args.iter().filter(|a| *a != "--vigiar").collect();
        loop {
            let inicio = std::time::Instant::now();
            // Depois de uma recompilação o executável em uso consta como "(deleted)": o caminho
            // sem essa marca é o binário novo.
            let eu = std::env::current_exe()?.to_string_lossy().trim_end_matches(" (deleted)").to_string();
            let st = Command::new(eu).arg("serve").args(&resto).status();
            let durou = inicio.elapsed();
            eprintln!("op serve saiu ({st:?}) depois de {} s; subindo de novo", durou.as_secs());
            // Caiu logo ao subir (porta ocupada por outro `op serve`, por exemplo): espera mais.
            std::thread::sleep(Duration::from_secs(if durou < Duration::from_secs(20) { 30 } else { 3 }));
        }
    }
    let porta: u16 = args.iter().position(|a| a == "--porta").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()).unwrap_or(8377);
    let local = args.iter().any(|a| a == "--local");
    // No login o Tailscale pode ainda não ter endereço: espera até dois minutos em vez de
    // desistir (em 22/12/2026 o serviço não subiu depois de um reinício por isso).
    let servir = args.first().map(String::as_str) != Some("endereco");
    let ip = if local {
        "127.0.0.1".to_string()
    } else {
        let prazo = std::time::Instant::now() + Duration::from_secs(if servir { 120 } else { 0 });
        loop {
            match ip_tailscale() {
                Ok(ip) if !ip.is_empty() => break ip,
                r if std::time::Instant::now() >= prazo => {
                    r?;
                    bail!("o Tailscale não informou o endereço desta máquina");
                }
                _ => std::thread::sleep(Duration::from_secs(2)),
            }
        }
    };
    let cod = codigo()?;
    if args.first().map(String::as_str) == Some("endereco") {
        let nome = Command::new("tailscale").args(["status", "--json"]).output().ok()
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            .and_then(|v| v["Self"]["DNSName"].as_str().map(|s| s.trim_end_matches('.').to_string()))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| ip.clone());
        return Ok(json!({ "ok": true, "endereco": format!("https://{nome}/{cod}/"), "sem_voz": format!("http://{nome}:{porta}/{cod}/"), "pelo_ip": format!("http://{ip}:{porta}/{cod}/") }));
    }
    // O endereço pode existir antes de a interface aceitar a porta: algumas tentativas.
    let mut tentativa = 0;
    let ouvinte = loop {
        match TcpListener::bind((ip.as_str(), porta)) {
            Ok(o) => break o,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse || tentativa >= 30 => bail!("não consegui abrir {ip}:{porta} ({e}); já há um `op serve` rodando?"),
            Err(_) => {
                tentativa += 1;
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    };
    eprintln!("op serve em {ip}:{porta}");
    // Pedido que estava "rodando" quando o serviço caiu não vai mais responder.
    liberar_celular("✗ o serviço reiniciou no meio deste pedido; peça de novo.");
    let _ = std::fs::remove_file(pasta_estado().join("celular.pid"));
    devolver_microfone();
    // Segunda porta, só nesta máquina: é por ela que o `tailscale serve` entrega a página em
    // HTTPS (o navegador do celular só libera o microfone em página segura). Mesmo código.
    if !local {
        if let Ok(interno) = TcpListener::bind(("127.0.0.1", porta)) {
            let cod = cod.clone();
            std::thread::spawn(move || {
                for con in interno.incoming().flatten() {
                    let cod = cod.clone();
                    std::thread::spawn(move || {
                        let _ = atender(con, &cod);
                    });
                }
            });
        }
    }
    for con in ouvinte.incoming().flatten() {
        let cod = cod.clone();
        std::thread::spawn(move || {
            let _ = atender(con, &cod);
        });
    }
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod testes {
    use super::*;

    const HISTORICO: &str = r#"{"frase":"(resposta)","quando_ms":5,"quem":"otto","resultado":"sobra de antes"}
{"frase":"abre o brave","quando_ms":10,"quem":"voce","resultado":"✓ feito em 80 ms"}
{"frase":"resume a página","quando_ms":20,"quem":"voce","resultado":"(foi para o modelo)","frase_inteira":"resume a página inteira, por favor"}
{"frase":"(comando)","quando_ms":21,"quem":"otto","resultado":"op texto --fim 400"}
{"frase":"(comando)","quando_ms":22,"quem":"otto","resultado":"op texto --inicio 400"}
{"frase":"(comando)","quando_ms":23,"quem":"otto","resultado":"op abrir brave"}
linha quebrada
{"frase":"(resposta)","quando_ms":30,"quem":"otto","resultado":"A página fala de","resultado_inteiro":"A página fala de trens."}
{"frase":"Pode enviar.","quando_ms":40,"quem":"voce","resultado":"✓ enviado para Ana"}
"#;

    #[test]
    fn historico_vira_trocas() {
        let t = trocas(HISTORICO);
        assert_eq!(t.len(), 4);
        assert_eq!((t[0].pedido.as_str(), t[0].resposta.as_str()), ("", "sobra de antes"));
        assert_eq!((t[1].pedido.as_str(), t[1].direto.as_str()), ("abre o brave", "✓ feito em 80 ms"));
        assert_eq!(t[2].pedido, "resume a página inteira, por favor");
        assert_eq!((t[2].direto.as_str(), t[2].resposta.as_str(), t[2].n_passos, t[2].fim_ms), ("", "A página fala de trens.", 3, 30));
        assert_eq!(t[2].passos, vec!["Lendo…".to_string(), "Abrindo brave…".to_string()]);
        assert_eq!(t[3].direto, "✓ enviado para Ana");
    }

    #[test]
    fn historico_em_paginas() {
        let t = trocas(HISTORICO);
        let p1 = pagina_do_historico(&t, u64::MAX, 2);
        assert_eq!(p1["trocas"].as_array().unwrap().len(), 2);
        assert_eq!((p1["trocas"][0]["quando_ms"].as_u64(), p1["mais"].as_bool(), p1["antes"].as_u64()), (Some(40), Some(true), Some(20)));
        let p2 = pagina_do_historico(&t, 20, 2);
        assert_eq!((p2["trocas"][0]["quando_ms"].as_u64(), p2["trocas"][1]["quando_ms"].as_u64(), p2["mais"].as_bool()), (Some(10), Some(5), Some(false)));
        assert_eq!(pagina_do_historico(&t, 5, 2)["trocas"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn consulta_do_endereco() {
        assert_eq!(consulta("antes=12&limite=3", "limite"), Some("3"));
        assert_eq!(consulta("antes=12", "id"), None);
        assert_eq!(consulta("", "id"), None);
    }

    #[test]
    fn codigo_compara_inteiro() {
        assert!(igual("abc123", "abc123"));
        assert!(!igual("abc123", "abc124"));
        assert!(!igual("abc12", "abc123"));
        assert!(!igual("", "abc123"));
    }

    #[test]
    fn tentaculo_pelo_celular_recusa_entrada_ruim() {
        for (rota, corpo) in [
            ("tentaculo/novo", r#"{"nome":"--modelo","tarefa":"uma tarefa qualquer"}"#),
            ("tentaculo/novo", r#"{"nome":"Pesquisa","tarefa":"--ler /home/eu"}"#),
            ("tentaculo/novo", r#"{"nome":"","tarefa":"uma tarefa qualquer"}"#),
            ("tentaculo/novo", "não é json"),
            ("tentaculo/dizer", r#"{"id":"../x","texto":"oi"}"#),
            ("tentaculo/parar", r#"{"id":"A B"}"#),
            ("tentaculo/arquivo", r#"{"id":"../../etc","nome":"passwd"}"#),
        ] {
            assert!(tentaculo_pelo_celular(rota, corpo.as_bytes()).is_err(), "{rota} {corpo}");
        }
    }
}
