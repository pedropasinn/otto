//! A mesa do Otto: um desktop só dele (Hyprland dentro de uma janela), com ponteiro e teclado
//! próprios, numa área de trabalho fixa. Pedidos demorados ou em paralelo rodam lá, sem tocar
//! no mouse, no teclado nem no foco do usuário; ele abre a área para assistir quando quiser.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn casa() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Pasta de controle. Fica fora do XDG_CACHE_HOME de propósito: quem roda dentro da mesa usa
/// outro cache, e os dois lados precisam enxergar o mesmo estado.
fn pasta() -> PathBuf {
    let p = casa().join(".cache/operador/mesa-otto");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn cache_da_mesa() -> PathBuf {
    casa().join(".cache/operador/mesa-xdg")
}

pub fn dentro() -> bool {
    std::env::var("OP_MESA").is_ok()
}

fn ambiente() -> Option<(String, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(pasta().join("ambiente.json")).ok()?).ok()?;
    Some((v["assinatura"].as_str()?.to_string(), v["wayland"].as_str()?.to_string()))
}

fn pasta_runtime() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })))
}

fn hyprctl_na_mesa(args: &[&str]) -> Option<String> {
    let (ass, way) = ambiente()?;
    let o = Command::new("hyprctl").args(args).env("HYPRLAND_INSTANCE_SIGNATURE", ass).env("WAYLAND_DISPLAY", way).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

pub fn viva() -> bool {
    ambiente().is_some_and(|(ass, _)| pasta_runtime().join("hypr").join(ass).exists()) && hyprctl_na_mesa(&["-j", "monitors"]).is_some_and(|t| t.trim_start().starts_with('['))
}

/// A área fixa: a décima do maior monitor (cada monitor tem um bloco de dez no Omarchy).
fn area() -> i64 {
    if let Ok(t) = std::fs::read_to_string(pasta().join("area")) {
        if let Ok(n) = t.trim().parse() {
            return n;
        }
    }
    let maior = crate::hypr::monitores().ok().and_then(|m| m.into_iter().filter(|m| !m.name.starts_with("HEADLESS") && m.name != "OTTO").max_by_key(|m| m.width * m.height).map(|m| m.name));
    let estado = std::env::var("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|_| casa().join(".local/state")).join("omarchy/monitors/workspaces");
    let bloco = maior
        .and_then(|nome| {
            std::fs::read_to_string(estado).ok()?.lines().find_map(|l| {
                let mut c = l.split('\t');
                let (b, con) = (c.next()?, c.next()?);
                (con == nome).then(|| b.parse::<i64>().ok()).flatten()
            })
        })
        .unwrap_or(0);
    let n = bloco * 10 + 10;
    let _ = std::fs::write(pasta().join("area"), n.to_string());
    n
}

fn hyprctl_anfitriao(args: &[&str]) -> Result<String> {
    let o = Command::new("hyprctl").args(args).output().context("hyprctl não respondeu")?;
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn listar(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default()
}

fn subir() -> Result<Value> {
    ensure!(!dentro(), "já estou dentro da mesa");
    if viva() {
        return Ok(json!({ "ok": true, "mesa": "já estava de pé", "area": area() }));
    }
    let cfg = pasta().join("mesa.lua");
    std::fs::write(
        &cfg,
        "-- Mesa do Otto: um Hyprland dentro de uma janela, com ponteiro e teclado próprios.\n\
         hl.monitor({ output = \"\", mode = \"preferred\", position = \"0x0\", scale = 1 })\n\
         -- O mouse e o teclado do usuário não entram aqui: só o Otto age na mesa.\n\
         hl.device({ name = \"wl_pointer\", enabled = false })\n\
         hl.device({ name = \"wl_keyboard\", enabled = false })\n",
    )?;
    let n = area();
    // A janela continua desenhando com a área escondida; sem isso a mesa congela.
    let _ = hyprctl_anfitriao(&["eval", "hl.window_rule({ name = \"otto-mesa\", match = { class = \"aquamarine\" }, render_unfocused = true })"]);
    let (hypr_dir, run) = (pasta_runtime().join("hypr"), pasta_runtime());
    let (antes_h, antes_w) = (listar(&hypr_dir), listar(&run));
    crate::hypr::despachar(&format!(
        "hl.dsp.exec_cmd({}, {{ workspace = \"{n} silent\" }})",
        crate::hypr::lua_str(&format!("Hyprland -c {}", cfg.display()))
    ))?;
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let (ass, way) = loop {
        let ass = listar(&hypr_dir).into_iter().find(|x| !antes_h.contains(x));
        let way = listar(&run).into_iter().find(|x| x.starts_with("wayland-") && !x.ends_with(".lock") && !antes_w.contains(x));
        if let (Some(a), Some(w)) = (ass, way) {
            break (a, w);
        }
        ensure!(std::time::Instant::now() < fim, "a mesa não subiu em 10 s");
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    std::fs::write(pasta().join("ambiente.json"), json!({ "assinatura": ass, "wayland": way }).to_string())?;
    std::thread::sleep(std::time::Duration::from_millis(800));
    manter_desenhando();
    Ok(json!({ "ok": true, "mesa": "subiu", "area": n }))
}

/// Prefixo para abrir programas na mesa: um barramento filtrado que esconde o portal do
/// sistema. Sem isso, "abrir arquivo" e "salvar como" de um programa da mesa aparecem na tela
/// do usuário, pelo portal, fora do alcance do Otto (visto em 22/12/2026).
pub fn prefixo_apps() -> String {
    if !dentro() {
        return String::new();
    }
    let soquete = pasta().join("barramento");
    let caminho = soquete.to_string_lossy().to_string();
    let vivo = || std::os::unix::net::UnixStream::connect(&soquete).is_ok();
    if !vivo() {
        let _ = std::fs::remove_file(&soquete);
        let real = format!("unix:path=/run/user/{}/bus", uid());
        let _ = Command::new("setsid")
            .args(["-f", "xdg-dbus-proxy", &real, &caminho, "--filter", "--talk=org.a11y.Bus", "--talk=org.freedesktop.Notifications", "--talk=ca.desrt.dconf"])
            .args(["--own=org.chromium.*", "--own=org.mpris.MediaPlayer2.*", "--own=org.libreoffice.*", "--own=org.gnome.*", "--own=org.gtk.*", "--own=com.github.*", "--own=org.kde.*", "--own=io.github.*"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        for _ in 0..20 {
            if vivo() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    if vivo() { format!("env DBUS_SESSION_BUS_ADDRESS=unix:path={caminho} GTK_USE_PORTAL=0 ") } else { String::new() }
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(1000)
}

/// Liga, na janela da mesa, o desenho em segundo plano. A regra só vale para janela nova;
/// para a que já existe é preciso marcar a propriedade.
pub fn manter_desenhando() {
    if dentro() {
        return;
    }
    for j in crate::hypr::janelas().unwrap_or_default().into_iter().filter(|j| j.class == "aquamarine") {
        let _ = crate::hypr::despachar(&format!("hl.dsp.window.set_prop({{ window = \"address:{}\", prop = \"render_unfocused\", value = \"1\" }})", j.address));
    }
}

/// `op mesa adotar`: põe a janela da mesa na área fixa e garante o desenho em segundo plano.
/// O processo do compositor da mesa, para reconhecer a janela dela entre outras "aquamarine"
/// (a bancada de testes tem a mesma classe).
fn pid_do_compositor() -> Option<i64> {
    let (ass, _) = ambiente()?;
    let v: Value = serde_json::from_str(&hyprctl_anfitriao(&["instances", "-j"]).ok()?).ok()?;
    v.as_array()?.iter().find(|i| i["instance"] == ass.as_str()).and_then(|i| i["pid"].as_i64())
}

fn janela_da_mesa() -> Option<crate::hypr::Janela> {
    let pid = pid_do_compositor()?;
    crate::hypr::janelas().ok()?.into_iter().find(|j| j.class == "aquamarine" && j.pid == pid)
}

/// O compositor da mesa continua rodando quando alguém fecha a janela dele, mas fica sem
/// saída: os pedidos rodam e nada aparece. Aqui a janela é recriada, levada para a área da
/// mesa, e o foco do usuário volta para onde estava.
fn garantir_janela() -> bool {
    if dentro() || !viva() {
        return false;
    }
    if janela_da_mesa().is_some() {
        return true;
    }
    let foco = crate::hypr::janela_ativa().ok().flatten().map(|j| j.address);
    let _ = hyprctl_na_mesa(&["output", "create", "wayland"]);
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if janela_da_mesa().is_some() {
            break;
        }
    }
    // A saída nova nasce numa área vazia: volta para a que tem as janelas da mesa.
    if let Some(n) = hyprctl_na_mesa(&["-j", "workspaces"]).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| {
        v.as_array()?.iter().filter(|w| w["windows"].as_i64().unwrap_or(0) > 0).max_by_key(|w| w["windows"].as_i64()).and_then(|w| w["name"].as_str().map(str::to_string))
    }) {
        let _ = hyprctl_na_mesa(&["dispatch", &format!("hl.dsp.focus({{ workspace = \"{n}\" }})")]);
    }
    let _ = arrumar();
    if let Some(f) = foco {
        let _ = crate::hypr::despachar(&format!("hl.dsp.focus({{ window = \"address:{f}\" }})"));
    }
    janela_da_mesa().is_some()
}

/// O caderno do Slate da mesa: o que tem uma nota com esse título, ou o mexido por último.
/// Ficam em `~/.cache/operador/mesa`, separados dos cadernos do usuário.
pub fn caderno_da_mesa(titulo: &str) -> Option<PathBuf> {
    let dir = casa().join(".cache/operador/mesa");
    let mut arqs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("caderno-") && n.ends_with(".json")))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    arqs.sort();
    arqs.reverse();
    let alvo = crate::apps::normalizar(titulo);
    if !alvo.is_empty() {
        for (_, p) in &arqs {
            let Ok(v) = std::fs::read_to_string(p).map_err(|_| ()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|_| ())) else { continue };
            let tem = v["notas"].as_array().is_some_and(|n| n.iter().any(|n| crate::apps::normalizar(n["titulo"].as_str().unwrap_or("")).contains(&alvo)))
                || crate::apps::normalizar(v["folha"]["titulo"].as_str().unwrap_or("")).contains(&alvo);
            if tem {
                return Some(p.clone());
            }
        }
    }
    arqs.into_iter().next().map(|(_, p)| p)
}

/// Abre (ou só confirma) o Slate da mesa, com o caderno da mesa. Vale de fora dela.
fn slate(args: &[String]) -> Result<Value> {
    ensure!(viva(), "a mesa não está de pé; rode `op mesa subir`");
    let tem = |t: Option<String>| t.and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v.as_array().is_some_and(|a| a.iter().any(|c| c["class"] == "slate")));
    if tem(hyprctl_na_mesa(&["-j", "clients"])) {
        return Ok(json!({ "ok": true, "slate": "já estava aberto na mesa" }));
    }
    let titulo = args.join(" ");
    let caderno = caderno_da_mesa(&titulo).context("a mesa ainda não tem caderno do Slate")?;
    let (ass, way) = ambiente().context("mesa sem ambiente")?;
    Command::new(casa().join(".local/bin/slate"))
        .arg(&caderno)
        .env("HYPRLAND_INSTANCE_SIGNATURE", ass)
        .env("WAYLAND_DISPLAY", way)
        .env_remove("DISPLAY")
        .env("XDG_CACHE_HOME", cache_da_mesa())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("não consegui abrir o Slate")?;
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if tem(hyprctl_na_mesa(&["-j", "clients"])) {
            return Ok(json!({ "ok": true, "slate": "aberto na mesa", "caderno": caderno }));
        }
    }
    bail!("abri o Slate da mesa, mas a janela não apareceu em 5 s")
}

fn arrumar() -> Result<Value> {
    ensure!(!dentro(), "já estou na mesa");
    let n = area();
    let pid = pid_do_compositor();
    for j in crate::hypr::janelas()?.into_iter().filter(|j| j.class == "aquamarine" && Some(j.pid) == pid) {
        crate::hypr::despachar(&format!("hl.dsp.window.move({{ workspace = \"{n}\", window = \"address:{}\", follow = false }})", j.address))?;
    }
    manter_desenhando();
    Ok(json!({ "ok": true, "area": n, "viva": viva() }))
}

fn vivo(pid: u32, marca: &str) -> bool {
    pid > 0 && std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|b| String::from_utf8_lossy(&b).replace('\0', " ").contains(marca))
}

fn pid_de(arquivo: &str) -> u32 {
    std::fs::read_to_string(pasta().join(arquivo)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

fn rodando() -> bool {
    vivo(pid_de("rodar.pid"), "mesa _rodar")
}

fn fila() -> Vec<Value> {
    std::fs::read_to_string(pasta().join("fila.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn pedido(args: &[String]) -> Result<Value> {
    ensure!(!dentro(), "já estou na mesa; faça o pedido você mesmo");
    let mut a = args.to_vec();
    let esforco = a.iter().position(|x| x == "--esforco").filter(|i| i + 1 < a.len()).map(|i| { let v = a.remove(i + 1); a.remove(i); v });
    // Ensaio: pedido de teste. Conversa e histórico separados, e nenhum aviso ao usuário.
    let ensaio = a.iter().position(|x| x == "--ensaio").map(|i| a.remove(i)).is_some();
    let texto = a.join(" ");
    ensure!(!texto.trim().is_empty(), "use: op mesa pedido \"O QUE FAZER\" [--esforco low|medium|high]");
    if !viva() {
        subir()?;
    }
    // Viva mas sem janela (alguém a fechou): recria antes de começar, senão nada aparece.
    if !dentro() {
        garantir_janela();
    }
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(pasta().join("fila.jsonl"))?;
    writeln!(f, "{}", json!({ "texto": texto, "esforco": esforco, "ensaio": ensaio, "quando_ms": crate::escuta::agora_ms() as u64 }))?;
    let ja = rodando();
    if !ja {
        let eu = std::env::current_exe()?.to_string_lossy().trim_end_matches(" (deleted)").to_string();
        Command::new("setsid").arg("-f").arg(eu).args(["mesa", "_rodar"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    }
    Ok(json!({ "ok": true, "mesa": if ja { "entrou na fila; faço quando terminar o que está em andamento" } else { "comecei na minha mesa" }, "area": area() }))
}

/// Roda a fila até esvaziar. Um pedido por vez: a mesa tem um ponteiro só.
fn rodar() -> Result<Value> {
    ensure!(!rodando(), "já há um executor na mesa");
    std::fs::write(pasta().join("rodar.pid"), std::process::id().to_string())?;
    let (ass, way) = ambiente().context("a mesa não está de pé")?;
    let cfg = crate::hud::config();
    // Vigia: se alguém fechar a janela da mesa com um pedido rodando, ela volta em até 5 s,
    // em vez de o pedido seguir às cegas até o fim.
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        if pasta().join("atual.json").exists() && janela_da_mesa().is_none() {
            garantir_janela();
        }
    });
    loop {
        let itens = fila();
        let Some(item) = itens.first().cloned() else { break };
        let resto: String = itens.iter().skip(1).map(|v| format!("{v}\n")).collect();
        std::fs::write(pasta().join("fila.jsonl"), resto)?;
        let texto = item["texto"].as_str().unwrap_or("").to_string();
        let esforco = item["esforco"].as_str().or(cfg["mesa_esforco"].as_str()).unwrap_or("medium").to_string();
        // Continua a conversa anterior da mesa se for recente: "agora acrescenta…" faz sentido.
        let ensaio = item["ensaio"] == true;
        let (arq_ultimo, arq_hist) = if ensaio { ("ensaio-ultimo.json", "ensaio.jsonl") } else { ("ultimo.json", "historico.jsonl") };
        let ultimo: Value = std::fs::read_to_string(pasta().join(arq_ultimo)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let recente = ultimo["fim_ms"].as_u64().is_some_and(|f| (crate::escuta::agora_ms() as u64).saturating_sub(f) < 2 * 3600 * 1000);
        let inicio = crate::escuta::agora_ms() as u64;
        std::fs::write(pasta().join("atual.json"), json!({ "texto": texto, "inicio_ms": inicio }).to_string())?;
        let mut c = Command::new("timeout");
        c.current_dir(crate::escuta::pasta_sessao())
            .args(["-k", "15", "2400"])
            .arg(crate::tentaculo::claude())
            .args(["-p", &format!("[na sua mesa] {texto}"), "--permission-mode", "dontAsk", "--output-format", "json"])
            .args(["--model", cfg["modelo"].as_str().unwrap_or("claude-opus-5-6"), "--effort", &esforco])
            .env("HYPRLAND_INSTANCE_SIGNATURE", &ass)
            .env("WAYLAND_DISPLAY", &way)
            .env_remove("DISPLAY")
            .env("XDG_CACHE_HOME", cache_da_mesa())
            .env("OP_MESA", "1")
            .env("OP_SEM_AVISO", "1")
            .env("OP_SEM_TMUX", "1")
            .env("OP_SEM_ABAIXAR", "1")
            .env("OP_ABRIR_COM", "gtk-launch")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let (true, Some(s)) = (recente, ultimo["sessao"].as_str().filter(|s| !s.is_empty())) {
            c.args(["--resume", s]);
        }
        let saida = c.spawn().and_then(|filho| {
            let _ = std::fs::write(pasta().join("claude.pid"), filho.id().to_string());
            filho.wait_with_output()
        });
        let _ = std::fs::remove_file(pasta().join("claude.pid"));
        let (resposta, sessao, nivel) = match saida {
            Ok(o) if o.status.code() == Some(124) => ("passou de 40 minutos e eu interrompi".to_string(), String::new(), 4u8),
            Ok(o) => {
                let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
                let r = v["result"].as_str().unwrap_or("").trim().to_string();
                let parado = o.status.code() == Some(143) || std::os::unix::process::ExitStatusExt::signal(&o.status).is_some();
                (if parado { "parado".into() } else if r.is_empty() { "terminei (sem resposta escrita)".into() } else { r }, v["session_id"].as_str().unwrap_or("").to_string(), if parado { 1 } else { 2 })
            }
            Err(e) => (format!("não consegui rodar: {e}"), String::new(), 4),
        };
        let fim = crate::escuta::agora_ms() as u64;
        let sessao = if sessao.is_empty() { ultimo["sessao"].as_str().unwrap_or("").to_string() } else { sessao };
        std::fs::write(pasta().join(arq_ultimo), json!({ "texto": texto, "resposta": resposta, "inicio_ms": inicio, "fim_ms": fim, "sessao": sessao }).to_string())?;
        // Histórico: com fila, só o último ficava guardado e os anteriores se perdiam.
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(pasta().join(arq_hist)) {
            use std::io::Write;
            let _ = writeln!(f, "{}", json!({ "texto": texto, "resposta": resposta, "inicio_ms": inicio, "fim_ms": fim }));
        }
        let _ = std::fs::remove_file(pasta().join("atual.json"));
        if nivel >= 2 && !ensaio {
            crate::tentaculo::aviso_avulso("mesa", "mesa", nivel, &resposta);
        }
    }
    let _ = std::fs::remove_file(pasta().join("rodar.pid"));
    Ok(json!({ "ok": true }))
}

/// Há um pedido rodando na mesa agora?
pub fn ocupada() -> bool {
    rodando()
}

fn parar() -> Result<Value> {
    let _ = std::fs::write(pasta().join("fila.jsonl"), "");
    let pid = pid_de("claude.pid");
    if pid > 0 && vivo(pid, "claude") {
        // O `timeout` repassa o sinal ao Claude.
        let _ = Command::new("kill").arg(pid.to_string()).status();
        return Ok(json!({ "ok": true, "mesa": "parei o que estava fazendo na mesa e esvaziei a fila" }));
    }
    Ok(json!({ "ok": true, "mesa": "não havia nada rodando na mesa" }))
}

/// O que o pedido em curso já fez: comandos rodados, falhas e há quanto tempo foi o último.
/// É a prova de que a mesa anda; sem comandos, ninguém deve dizer que ela está desenhando.
fn andamento(inicio_ms: u64) -> Value {
    use std::io::{Read, Seek, SeekFrom};
    let mut texto = String::new();
    if let Ok(mut f) = std::fs::File::open(cache_da_mesa().join("operador/tempos.jsonl")) {
        let tam = f.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = f.seek(SeekFrom::Start(tam.saturating_sub(400_000)));
        let mut bruto = Vec::new();
        let _ = f.read_to_end(&mut bruto);
        texto = String::from_utf8_lossy(&bruto).to_string();
    }
    let ops: Vec<Value> = texto.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["ev"] == "op" && v["ms"].as_u64().unwrap_or(0) >= inicio_ms).collect();
    let agora = crate::escuta::agora_ms() as u64;
    let ultimo = ops.last();
    json!({
        "comandos": ops.len(),
        "falhas": ops.iter().filter(|v| v["ok"] == false).count(),
        "ultimo_comando": ultimo.map(|v| v["cmd"].clone()),
        "ultimo_ha_s": ultimo.and_then(|v| v["ms"].as_u64()).map(|m| agora.saturating_sub(m) / 1000),
        "rodando_ha_s": agora.saturating_sub(inicio_ms) / 1000,
    })
}

fn estado() -> Value {
    let ler = |n: &str| std::fs::read_to_string(pasta().join(n)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut atual = if rodando() { ler("atual.json") } else { None };
    if let Some(a) = atual.as_mut() {
        let inicio = a["inicio_ms"].as_u64().unwrap_or(0);
        a["andamento"] = andamento(inicio);
    }
    let recentes: Vec<Value> = std::fs::read_to_string(pasta().join("historico.jsonl")).unwrap_or_default().lines().rev().take(5).filter_map(|l| serde_json::from_str(l).ok()).collect();
    json!({ "ok": true, "viva": viva(), "janela": dentro() || janela_da_mesa().is_some(), "area": area(), "rodando": atual, "na_fila": fila().len(), "ultimo": ler("ultimo.json"), "recentes": recentes })
}

/// Linha para o contexto do Otto de voz: o que a mesa está fazendo.
pub fn para_contexto() -> String {
    if dentro() || !rodando() {
        return String::new();
    }
    let atual: Value = std::fs::read_to_string(pasta().join("atual.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    format!("Na sua mesa, agora: {} ({} na fila).\n", atual["texto"].as_str().unwrap_or("?").chars().take(140).collect::<String>(), fila().len())
}

pub fn comando(args: &[String]) -> Result<Value> {
    match args.first().map(String::as_str).unwrap_or("estado") {
        "estado" => Ok(estado()),
        "subir" => subir(),
        "arrumar" => arrumar(),
        "pedido" => pedido(&args[1..]),
        "_rodar" => rodar(),
        "parar" => parar(),
        "resultado" => Ok(estado()["ultimo"].clone()),
        "slate" => slate(&args[1..]),
        "mostrar" => {
            ensure!(!dentro(), "já estou na mesa");
            ensure!(garantir_janela(), "a mesa está sem janela e não consegui recriá-la; rode `op mesa subir`");
            crate::hypr::despachar(&format!("hl.dsp.focus({{ workspace = \"{}\" }})", area()))?;
            Ok(json!({ "ok": true, "mesa": "mostrando" }))
        }
        outro => bail!("op mesa: `{outro}` não existe (estado, subir, pedido, parar, resultado, mostrar, slate)"),
    }
}
