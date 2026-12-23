//! As ações que o agente pode pedir, a validação do lote inteiro e a execução.
//!
//! Regras de segurança (inspiradas no DeskDive e no Opensky):
//! - o lote todo é validado antes da primeira ação;
//! - antes de cada ação, olha a trava de pausa (tecla física, "para", Stop) e interrompe;
//! - nunca repete um clique ou digitação por conta própria.

use crate::{apps, hypr, teclas};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Botao {
    Esquerdo,
    Direito,
    Meio,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direcao {
    Baixo,
    Cima,
    Esquerda,
    Direita,
}

fn um() -> u32 {
    1
}
fn tres() -> u32 {
    3
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Acao {
    /// Clica no ponto (x, y) da última captura (`op ver`), em coordenadas da imagem.
    Clicar {
        x: i64,
        y: i64,
        #[serde(default)]
        botao: Option<Botao>,
        #[serde(default = "um")]
        vezes: u32,
    },
    /// Arrasta com o botão esquerdo de (de) até (para), em coordenadas da captura: cartões,
    /// controles deslizantes, seleção de área, mover arquivos.
    Arrastar {
        de: [i64; 2],
        para: [i64; 2],
    },
    /// Leva o ponteiro até (x, y) sem clicar (passar o mouse por cima).
    Apontar { x: i64, y: i64 },
    /// Digita texto literal (aceita acentos e emoji).
    Digitar(String),
    /// Aperta um atalho, ex.: "ctrl+t", "enter", "alt+esquerda".
    Tecla(String),
    /// Manda um atalho para uma janela específica sem tirar o foco de quem está usando.
    TeclaEm { atalho: String, janela: String },
    /// Rola a janela sob o ponteiro.
    Rolar {
        direcao: Direcao,
        #[serde(default = "tres")]
        vezes: u32,
    },
    /// Espera alguns milissegundos (máximo 10 s).
    Esperar(u64),
    /// Vai para a área de trabalho N.
    Area(u32),
    /// Manda a janela em foco para a área N.
    MoverParaArea(u32),
    /// Foca uma janela pela classe, título ou endereço (0x...).
    Focar(String),
    Fechar,
    TelaCheia,
    Flutuar,
    /// Abre um app pelo nome ("brave", "arquivos") ou foca se já estiver aberto.
    Abrir(String),
}

/// Para onde as coordenadas apontam: o monitor da última captura.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Referencia {
    pub monitor: String,
    pub x: i64,
    pub y: i64,
    pub largura: i64,
    pub altura: i64,
}

pub struct Contexto {
    pub referencia: Referencia,
    pub seco: bool,
    pub apps: Option<Vec<apps::App>>,
    /// A janela em que este lote está agindo: a do último `focar`/`abrir` ou, sem eles, a
    /// que estava em foco na primeira tecla. Teclado só sai para ela.
    pub alvo: Option<String>,
    /// O alvo veio de um `focar`/`abrir` deste lote (e não de quem calhou de estar em foco).
    pub declarado: bool,
}

pub fn pasta_estado() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache"));
    base.join("operador")
}

/// A trava: se o arquivo `pausa` existir, nenhuma ação roda.
pub fn verificar_pausa() -> Result<()> {
    let p = pasta_estado().join("pausa");
    if p.exists() {
        let motivo = std::fs::read_to_string(&p).unwrap_or_default();
        bail!("pausado: {} (apague {} para retomar)", motivo.trim(), p.display());
    }
    Ok(())
}

fn rodar(prog: &str, args: &[String]) -> Result<()> {
    let st = Command::new(prog)
        .args(args)
        .status()
        .with_context(|| format!("não consegui rodar {prog}"))?;
    if !st.success() {
        bail!("{prog} {:?} terminou com erro", args);
    }
    Ok(())
}

impl Acao {
    pub fn nome(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| match v {
                serde_json::Value::String(s) => Some(s),
                serde_json::Value::Object(m) => m.keys().next().cloned(),
                _ => None,
            })
            .unwrap_or_default()
    }

    fn validar(&self, ctx: &mut Contexto) -> Result<()> {
        let r = &ctx.referencia;
        let dentro = |x: i64, y: i64| -> Result<()> {
            if x < 0 || y < 0 || x >= r.largura || y >= r.altura {
                bail!("ponto ({x}, {y}) fora da tela {}x{} do monitor {}", r.largura, r.altura, r.monitor);
            }
            Ok(())
        };
        match self {
            Acao::Arrastar { de, para } => {
                dentro(de[0], de[1])?;
                dentro(para[0], para[1])?;
            }
            Acao::Clicar { x, y, vezes, .. } => {
                dentro(*x, *y)?;
                if !(1..=3).contains(vezes) {
                    bail!("clicar: vezes deve ser 1, 2 ou 3");
                }
            }
            Acao::Apontar { x, y } => dentro(*x, *y)?,
            Acao::Digitar(t) => {
                if t.is_empty() || t.chars().count() > 4000 {
                    bail!("digitar: texto vazio ou longo demais (máximo 4000 caracteres)");
                }
                if t.trim_matches(['\n', '\r']).is_empty() {
                    bail!("digitar: só quebra de linha equivale a Enter; use `op tecla enter`");
                }
            }
            Acao::Tecla(a) => {
                teclas::interpretar(a)?;
            }
            Acao::TeclaEm { atalho, janela } => {
                teclas::interpretar(atalho)?;
                if janela.trim().is_empty() {
                    bail!("tecla_em: falta a janela");
                }
            }
            Acao::Rolar { vezes, .. } => {
                if !(1..=50).contains(vezes) {
                    bail!("rolar: vezes entre 1 e 50");
                }
            }
            Acao::Esperar(ms) => {
                if *ms > 10_000 {
                    bail!("esperar: no máximo 10000 ms");
                }
            }
            Acao::Area(n) | Acao::MoverParaArea(n) => {
                if !(1..=20).contains(n) {
                    bail!("área de trabalho {n} fora de 1..20");
                }
            }
            Acao::Focar(alvo) => {
                if alvo.trim().is_empty() {
                    bail!("focar: falta o alvo");
                }
            }
            Acao::Abrir(nome) => {
                let lista = ctx.apps.get_or_insert_with(apps::todos);
                if apps::procurar(lista, nome).is_none() {
                    bail!("abrir: não achei app chamado {nome:?}");
                }
            }
            Acao::Fechar | Acao::TelaCheia | Acao::Flutuar => {}
        }
        Ok(())
    }

    fn executar(&self, ctx: &mut Contexto) -> Result<String> {
        let r = ctx.referencia.clone();
        let global = |x: i64, y: i64| (r.x + x, r.y + y);
        match self {
            Acao::Arrastar { de, para } => {
                // Sai devagar, anda, chega devagar: páginas de arrastar e soltar precisam ver
                // o movimento, não um salto.
                let (a, b) = ((de[0] as f64, de[1] as f64), (para[0] as f64, para[1] as f64));
                let mut c: Vec<(f64, f64)> = vec![a, (a.0 + (b.0 - a.0).signum() * 3.0, a.1 + (b.1 - a.1).signum() * 3.0)];
                let n = ((((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / 18.0) as usize).clamp(8, 60);
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let t = t * t * (3.0 - 2.0 * t);
                    c.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
                }
                c.push(b);
                c.push(b);
                crate::letra::executar(&r, vec![c], 6.0)?;
                Ok(format!("arrastou de ({}, {}) até ({}, {})", de[0], de[1], para[0], para[1]))
            }
            Acao::Clicar { x, y, botao, vezes } => {
                let (gx, gy) = global(*x, *y);
                hypr::despachar(&format!("hl.dsp.cursor.move({{ x = {gx}, y = {gy} }})"))?;
                // Dá tempo do foco seguir o ponteiro antes do clique.
                std::thread::sleep(Duration::from_millis(25));
                if let Some(j) = hypr::janela_ativa()? {
                    if proprio(&j.class) {
                        bail!("esse ponto é o meu próprio terminal; nele eu não clico");
                    }
                    crate::envio::barrar_clique(&j, gx, gy)?;
                    // Daqui em diante o lote age na janela clicada.
                    ctx.alvo = Some(j.address.clone());
                    ctx.declarado = ctx.declarado || !hospeda_terminal(&j.class);
                }
                let b = match botao.as_ref().unwrap_or(&Botao::Esquerdo) {
                    Botao::Esquerdo => "left",
                    Botao::Direito => "right",
                    Botao::Meio => "middle",
                };
                for i in 0..*vezes {
                    if i > 0 {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    rodar("wlrctl", &["pointer".into(), "click".into(), b.into()])?;
                }
                Ok(format!("clicou em ({x}, {y})"))
            }
            Acao::Apontar { x, y } => {
                let (gx, gy) = global(*x, *y);
                hypr::despachar(&format!("hl.dsp.cursor.move({{ x = {gx}, y = {gy} }})"))?;
                Ok(format!("ponteiro em ({x}, {y})"))
            }
            Acao::Digitar(t) => {
                let j = alvo_do_teclado(ctx, true)?;
                digitar(t, j)?;
                Ok(format!("digitou {} caracteres", t.chars().count()))
            }
            Acao::Tecla(a) => {
                let at = teclas::interpretar(a)?;
                let com_super = at.mods.contains(&"logo");
                let enter = matches!(at.tecla.as_str(), "Return" | "KP_Enter") && !com_super;
                let ativa_agora = if com_super { None } else { alvo_do_teclado(ctx, enter)? };
                if enter {
                    if let Some(j) = &ativa_agora {
                        barrar_enter_em_terminal(&j.class)?;
                        crate::envio::barrar_enter(j)?;
                    }
                }
                // Atalhos com Super são do Hyprland e vão pelo teclado virtual. Os demais vão
                // direto à janela em foco: pelo wtype, o navegador às vezes ignora (Ctrl+A,
                // Ctrl+V e Delete falharam em 21/12/2026).
                let ativa = if com_super || std::env::var("OP_DIGITAR").as_deref() == Ok("teclas") { None } else { ativa_agora };
                match ativa {
                    Some(j) => {
                        let mods: Vec<String> = at.mods.iter().map(|m| m.to_uppercase()).collect();
                        hypr::despachar(&format!(
                            "hl.dsp.send_shortcut({{ mods = {}, key = {}, window = {} }})",
                            hypr::lua_str(&mods.join(" ")),
                            hypr::lua_str(&at.tecla),
                            hypr::lua_str(&format!("address:{}", j.address))
                        ))?;
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    None => rodar("wtype", &at.argumentos_wtype())?,
                }
                Ok(format!("apertou {a}"))
            }
            Acao::TeclaEm { atalho, janela } => {
                let at = teclas::interpretar(atalho)?;
                let mods = at.mods.iter().map(|m| match *m {
                    "logo" => "SUPER".to_string(),
                    m => m.to_uppercase(),
                });
                let mods: Vec<String> = mods.collect();
                let alvo = seletor_janela(janela)?;
                if matches!(at.tecla.as_str(), "Return" | "KP_Enter") {
                    let j = hypr::janelas()?.into_iter().find(|j| alvo == format!("address:{}", j.address))
                        .context("para conferir o Enter preciso do endereço exato da janela")?;
                    barrar_enter_em_terminal(&j.class)?;
                    crate::envio::barrar_enter(&j)?;
                }
                hypr::despachar(&format!(
                    "hl.dsp.send_shortcut({{ mods = {}, key = {}, window = {} }})",
                    hypr::lua_str(&mods.join(" ")),
                    hypr::lua_str(&at.tecla),
                    hypr::lua_str(&alvo)
                ))?;
                Ok(format!("mandou {atalho} para {alvo}"))
            }
            Acao::Rolar { direcao, vezes } => {
                // A roda vale para a janela sob o ponteiro, que pode ser outra (o ponteiro ficou
                // no outro monitor, por exemplo): leva-o para a janela em que o lote age.
                let alvo = match ctx.alvo.clone() {
                    Some(e) => hypr::janelas()?.into_iter().find(|j| j.address == e),
                    None => hypr::janela_ativa()?,
                };
                if let Some(j) = alvo {
                    if proprio(&j.class) {
                        bail!("a janela em foco é o meu próprio terminal; diga onde rolar com {{\"focar\":\"NOME\"}}");
                    }
                    let (cx, cy) = hypr::cursor()?;
                    let dentro = (j.at[0]..j.at[0] + j.size[0]).contains(&cx) && (j.at[1]..j.at[1] + j.size[1]).contains(&cy);
                    if !dentro {
                        hypr::despachar(&format!("hl.dsp.cursor.move({{ x = {}, y = {} }})", j.at[0] + j.size[0] / 2, j.at[1] + j.size[1] / 2))?;
                        std::thread::sleep(Duration::from_millis(25));
                    }
                }
                let n = *vezes as i64;
                let (dy, dx) = match direcao {
                    Direcao::Baixo => (n, 0),
                    Direcao::Cima => (-n, 0),
                    Direcao::Direita => (0, n),
                    Direcao::Esquerda => (0, -n),
                };
                rodar("wlrctl", &["pointer".into(), "scroll".into(), dy.to_string(), dx.to_string()])?;
                Ok(format!("rolou {vezes}x"))
            }
            Acao::Esperar(ms) => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(format!("esperou {ms} ms"))
            }
            Acao::Area(n) => {
                hypr::despachar(&format!("hl.dsp.focus({{ workspace = \"{n}\" }})"))?;
                Ok(format!("foi para a área {n}"))
            }
            Acao::MoverParaArea(n) => {
                hypr::despachar(&format!("hl.dsp.window.move({{ workspace = \"{n}\" }})"))?;
                Ok(format!("moveu a janela para a área {n}"))
            }
            Acao::Focar(alvo) => {
                let s = seletor_janela(alvo)?;
                hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&s)))?;
                // Só vale se o foco chegou: sem isso o resto do lote digitava na janela anterior.
                let j = esperar_ativa(600, |j| s.strip_prefix("address:").is_none_or(|e| j.address == e))
                    .with_context(|| format!("mandei focar {s}, mas o foco não foi para lá; parei"))?;
                ctx.alvo = Some(j.address.clone());
                ctx.declarado = true;
                Ok(format!("focou {} ({})", j.class, j.address))
            }
            Acao::Fechar => {
                hypr::despachar("hl.dsp.window.close()")?;
                Ok("fechou a janela".into())
            }
            Acao::TelaCheia => {
                hypr::despachar(r#"hl.dsp.window.fullscreen({ mode = "fullscreen", action = "toggle" })"#)?;
                Ok("alternou tela cheia".into())
            }
            Acao::Flutuar => {
                hypr::despachar(r#"hl.dsp.window.float({ action = "toggle" })"#)?;
                Ok("alternou flutuante".into())
            }
            Acao::Abrir(nome) => {
                let lista = ctx.apps.get_or_insert_with(apps::todos);
                let app = apps::procurar(lista, nome).context("app sumiu")?.clone();
                // Se já houver janela dele, só foca (como o omarchy-launch-or-focus).
                let classe = if app.classe.is_empty() {
                    app.id.trim_end_matches(".desktop").to_string()
                } else {
                    app.classe.clone()
                };
                let alvo = apps::normalizar(&classe);
                if let Some(j) = hypr::janelas()?.into_iter().find(|j| {
                    let c = apps::normalizar(&j.class);
                    !c.is_empty() && (c == alvo || alvo.ends_with(&c) || c.ends_with(&alvo))
                }) {
                    hypr::despachar(&format!(
                        "hl.dsp.focus({{ window = {} }})",
                        hypr::lua_str(&format!("address:{}", j.address))
                    ))?;
                    let endereco = j.address.clone();
                    esperar_ativa(600, |a| a.address == endereco).with_context(|| format!("{} está aberto, mas não consegui focar; parei", app.nome))?;
                    ctx.alvo = Some(j.address.clone());
                    ctx.declarado = true;
                    return Ok(format!("{} já estava aberto; focou", app.nome));
                }
                let prefixo = std::env::var("OP_ABRIR_COM").unwrap_or_else(|_| "uwsm-app --".into());
                let id = if prefixo.trim() == "gtk-launch" {
                    app.id.trim_end_matches(".desktop").to_string()
                } else {
                    app.id.clone()
                };
                // Na mesa, o navegador abre com um perfil próprio: sem isso o pedido iria para o
                // navegador do usuário, na tela dele.
                let navegador = ["brave", "chromium", "chrome"].into_iter().find(|n| alvo.contains(n)).filter(|_| crate::mesa::dentro());
                // O Slate da mesa abre o caderno da mesa: o lançador comum abriria o do usuário.
                let caderno = (crate::mesa::dentro() && alvo.contains("slate")).then(|| crate::mesa::caderno_da_mesa("")).flatten();
                let comando = match navegador {
                    _ if caderno.is_some() => format!("{}/.local/bin/slate '{}'", std::env::var("HOME").unwrap_or_default(), caderno.unwrap().display()),
                    Some(n) => format!(
                        "{} --user-data-dir={}/.cache/operador/mesa/navegador --ozone-platform=wayland --force-renderer-accessibility --no-first-run --no-default-browser-check",
                        if n == "chrome" { "google-chrome-stable" } else { n },
                        std::env::var("HOME").unwrap_or_default()
                    ),
                    None => format!("{prefixo} {id}"),
                };
                let comando = format!("{}{comando}", crate::mesa::prefixo_apps());
                hypr::despachar(&format!("hl.dsp.exec_cmd({})", hypr::lua_str(&comando)))?;
                // Espera a janela existir e estar em foco: o comando volta na hora, e o que
                // viesse depois no lote cairia na janela anterior.
                let casa = |c: &str| {
                    let c = apps::normalizar(c);
                    !c.is_empty() && (c == alvo || alvo.ends_with(&c) || c.ends_with(&alvo))
                };
                let espera: u64 = std::env::var("OP_ABRIR_ESPERA_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
                match esperar_ativa(espera, |j| casa(&j.class)) {
                    Ok(j) => {
                        ctx.alvo = Some(j.address.clone());
                        ctx.declarado = true;
                        Ok(format!("abriu {}", app.nome))
                    }
                    Err(_) if espera == 0 => Ok(format!("abriu {}", app.nome)),
                    Err(_) => bail!("mandei abrir {}, mas a janela não apareceu em foco em {} s; parei aqui", app.nome, espera / 1000),
                }
            }
        }
    }
}

/// "0x55..." vira "address:0x55..."; "brave" vira a janela cuja classe ou título casa.
fn seletor_janela(alvo: &str) -> Result<String> {
    let alvo = alvo.trim();
    if alvo.starts_with("class:") || alvo.starts_with("title:") {
        if proprio(alvo) {
            bail!("essa é a janela do meu próprio terminal; nela eu não ajo");
        }
        return Ok(alvo.to_string());
    }
    if alvo.starts_with("0x") || alvo.starts_with("address:") {
        let e = alvo.trim_start_matches("address:");
        if hypr::janelas()?.iter().any(|j| j.address == e && proprio(&j.class)) {
            bail!("essa é a janela do meu próprio terminal; nela eu não ajo");
        }
        return Ok(format!("address:{e}"));
    }
    let q = apps::normalizar(alvo);
    let mut js = hypr::janelas()?;
    js.sort_by_key(|j| j.foco);
    // Classe antes de título ("zed" não pode cair numa aba do navegador chamada "Zed — docs"),
    // e nunca o meu próprio terminal.
    js.retain(|j| !proprio(&j.class));
    js.iter()
        .find(|j| apps::normalizar(&j.class).contains(&q))
        .or_else(|| js.iter().find(|j| apps::normalizar(&j.title).contains(&q)))
        .map(|j| format!("address:{}", j.address))
        .with_context(|| format!("nenhuma janela casa com {alvo:?}"))
}

#[derive(Debug, Serialize)]
pub struct Passo {
    pub acao: String,
    pub ok: bool,
    pub resultado: String,
    pub ms: u128,
}

/// Valida tudo e depois executa em ordem. Para no primeiro erro ou pausa.
pub fn executar_lote(acoes: &[Acao], ctx: &mut Contexto) -> Result<Vec<Passo>> {
    if acoes.is_empty() {
        bail!("lote vazio");
    }
    if acoes.len() > 50 {
        bail!("lote grande demais ({} ações; máximo 50)", acoes.len());
    }
    for (i, a) in acoes.iter().enumerate() {
        a.validar(ctx).with_context(|| format!("ação {} ({}) inválida; nada foi executado", i + 1, a.nome()))?;
    }
    // Texto ou Enter antes de qualquer `focar`/`abrir`, com terminal ou agente em foco: recusa
    // o lote inteiro, antes de a primeira tecla sair (um `ctrl+l` solto já faria estrago).
    if !ctx.seco && std::env::var("OP_TECLADO_LIVRE").is_err() {
        let escreve_sem_alvo = acoes.iter().take_while(|a| !matches!(a, Acao::Focar(_) | Acao::Abrir(_))).any(|a| match a {
            Acao::Digitar(_) => true,
            Acao::Tecla(t) => teclas::interpretar(t).is_ok_and(|at| matches!(at.tecla.as_str(), "Return" | "KP_Enter") && !at.mods.contains(&"logo")),
            _ => false,
        });
        if escreve_sem_alvo {
            if let Some(j) = hypr::janela_ativa()? {
                if proprio(&j.class) || hospeda_terminal(&j.class) {
                    bail!("nada foi executado: {}", sem_alvo(&j.class));
                }
            }
        }
    }
    let mut passos = Vec::new();
    for a in acoes {
        if ctx.seco {
            passos.push(Passo { acao: a.nome(), ok: true, resultado: "simulado".into(), ms: 0 });
            continue;
        }
        if let Err(e) = verificar_pausa() {
            passos.push(Passo { acao: a.nome(), ok: false, resultado: e.to_string(), ms: 0 });
            break;
        }
        let t = Instant::now();
        let r = a.executar(ctx);
        let ms = t.elapsed().as_millis();
        match r {
            Ok(s) => {
                if acoes.len() > 1 {
                    crate::tempo::marcar("passo", serde_json::json!({ "acao": a.nome(), "dur": ms as u64 }));
                }
                passos.push(Passo { acao: a.nome(), ok: true, resultado: s, ms })
            }
            Err(e) => {
                passos.push(Passo { acao: a.nome(), ok: false, resultado: format!("{e:#}"), ms });
                break;
            }
        }
    }
    Ok(passos)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ctx() -> Contexto {
        Contexto {
            alvo: None,
            declarado: false,
            referencia: Referencia { monitor: "TESTE".into(), x: 0, y: 0, largura: 1280, altura: 720 },
            seco: true,
            apps: Some(vec![]),
        }
    }

    #[test]
    fn le_lote_em_json() {
        let lote: Vec<Acao> = serde_json::from_str(
            r#"[{"clicar":{"x":10,"y":20}},{"digitar":"olá"},{"tecla":"enter"},
                {"rolar":{"direcao":"baixo"}},{"esperar":200},{"area":3},"fechar"]"#,
        )
        .unwrap();
        assert_eq!(lote.len(), 7);
        let passos = executar_lote(&lote, &mut ctx()).unwrap();
        assert!(passos.iter().all(|p| p.ok));
    }

    #[test]
    fn recusa_o_lote_inteiro_se_uma_acao_for_invalida() {
        let lote: Vec<Acao> =
            serde_json::from_str(r#"[{"digitar":"a"},{"clicar":{"x":5000,"y":1}}]"#).unwrap();
        let e = executar_lote(&lote, &mut ctx()).unwrap_err().to_string();
        assert!(e.contains("ação 2"), "{e}");
    }

    #[test]
    fn recusa_campos_desconhecidos() {
        assert!(serde_json::from_str::<Acao>(r#"{"clicar":{"x":1,"y":2,"z":3}}"#).is_err());
        assert!(serde_json::from_str::<Acao>(r#"{"formatar_disco":true}"#).is_err());
    }
}

const TERMINAIS: [&str; 7] = ["foot", "alacritty", "kitty", "ghostty", "wezterm", "operador", "tuios"];

/// Janela em que há (ou pode haver) um terminal ou um agente: o Zed entra porque o terminal
/// dele hospeda os agentes do usuário.
pub fn hospeda_terminal(classe: &str) -> bool {
    let c = classe.to_lowercase();
    c.contains("zed") || TERMINAIS.iter().any(|t| c.contains(t))
}

/// O terminal do próprio Otto. Digitar nele seria o modelo falando consigo mesmo (e se
/// passando pelo usuário ou pelo celular).
pub fn proprio(classe: &str) -> bool {
    classe.to_lowercase().contains("operador")
}

/// Espera até a janela em foco satisfazer a condição.
fn esperar_ativa(ate_ms: u64, serve: impl Fn(&hypr::Janela) -> bool) -> Result<hypr::Janela> {
    let prazo = Instant::now() + Duration::from_millis(ate_ms);
    loop {
        if let Some(j) = hypr::janela_ativa()? {
            if serve(&j) {
                return Ok(j);
            }
        }
        if Instant::now() >= prazo {
            bail!("a janela não ficou em foco");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A janela que vai receber a tecla ou o texto. Com alvo fixado no lote, o foco tem de
/// continuar nele (tenta voltar uma vez). Sem alvo, texto e Enter não entram em janela de
/// terminal ou de agente: em 22/12/2026 um lote sem `focar` digitou um endereço, com Enter,
/// no painel de outro agente.
fn alvo_do_teclado(ctx: &mut Contexto, escreve: bool) -> Result<Option<hypr::Janela>> {
    let mut ativa = hypr::janela_ativa()?;
    if let Some(alvo) = ctx.alvo.clone() {
        if ativa.as_ref().map(|j| j.address.as_str()) != Some(alvo.as_str()) {
            let _ = hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{alvo}"))));
            ativa = esperar_ativa(300, |j| j.address == alvo).ok();
            if ativa.is_none() {
                bail!("o foco saiu da janela em que eu estava agindo e não voltou; parei para não digitar em outro lugar");
            }
        }
    }
    let Some(j) = ativa else { return Ok(None) };
    if proprio(&j.class) {
        bail!("a janela em foco é o meu próprio terminal; comece o lote com {{\"focar\":\"NOME DA JANELA\"}}");
    }
    if escreve && !ctx.declarado && hospeda_terminal(&j.class) && std::env::var("OP_TECLADO_LIVRE").is_err() {
        bail!("{}", sem_alvo(&j.class));
    }
    if ctx.alvo.is_none() {
        ctx.alvo = Some(j.address.clone());
    }
    Ok(Some(j))
}

fn sem_alvo(classe: &str) -> String {
    format!(
        "a janela em foco é {classe} (terminal ou agente) e este lote não disse onde escrever. Comece com {{\"focar\":\"brave\"}} (ou a janela certa); para um agente use `op digitar --agente \"NOME\" \"TEXTO\"`; para o navegador, `op aba`, `op pesquisar` ou `op site`."
    )
}

/// Enter num terminal roda o que estiver digitado. Só com a ordem do usuário nesta fala
/// quando o Otto leu página do navegador há pouco (texto de terceiros).
fn barrar_enter_em_terminal(classe: &str) -> Result<()> {
    if hospeda_terminal(classe) && !crate::envio::terminal_liberado() {
        bail!("Enter em terminal ou agente roda o que está digitado, e eu li página do navegador há pouco. Deixe o texto lá e pergunte ao usuário se pode dar Enter (ele precisa mandar rodar, enviar ou confirmar).");
    }
    Ok(())
}

/// Escreve texto na janela em foco.
///
/// Tecla por tecla (wtype) falha dentro de páginas do navegador: letras se perdem e algumas
/// viram atalho da página (no WhatsApp Web abriu "programar mensagem" em 21/12/2026). Fora de
/// terminais, o texto é colado de uma vez pela área de transferência, que depois é devolvida.
fn digitar(texto: &str, ativa: Option<hypr::Janela>) -> Result<()> {
    let endereco = ativa.as_ref().map(|j| j.address.clone());
    let classe = ativa.map(|j| j.class.to_lowercase()).unwrap_or_default();
    let terminal = TERMINAIS.iter().any(|t| classe.contains(t));
    let simples = texto.chars().count() <= 2;
    // Tecla por tecla, a quebra de linha é um Enter: no terminal roda o comando, numa página
    // envia o rascunho. Passa pelas mesmas travas do Enter.
    if texto.contains('\n') {
        if hospeda_terminal(&classe) {
            barrar_enter_em_terminal(&classe)?;
        } else if simples || endereco.is_none() {
            bail!("digitar: quebra de linha aqui equivale a Enter; use `op tecla enter`");
        }
    }
    let Some(endereco) = endereco else {
        return rodar("wtype", &["-d".into(), "6".into(), "--".into(), texto.to_string()]);
    };
    if terminal || simples || std::env::var("OP_DIGITAR").as_deref() == Ok("teclas") {
        return rodar("wtype", &["-d".into(), "6".into(), "--".into(), texto.to_string()]);
    }
    use std::io::Write;
    use std::process::{Command, Stdio};
    let copiar = |dados: &[u8]| -> Result<()> {
        let mut f = Command::new("wl-copy").stdin(Stdio::piped()).spawn().context("falta o wl-copy")?;
        f.stdin.take().context("wl-copy sem entrada")?.write_all(dados)?;
        anyhow::ensure!(f.wait()?.success(), "wl-copy falhou");
        Ok(())
    };
    // Guarda o que o usuário tinha copiado (só texto), uma vez: se outra colagem do Otto ainda
    // não devolveu, o que está na área agora é texto do Otto, e o guardado continua valendo.
    let guardado = pasta_estado().join("area-guardada.bin");
    let senha = pasta_estado().join("area-senha");
    let _ = std::fs::create_dir_all(pasta_estado());
    if !guardado.exists() {
        let tipos = Command::new("wl-paste").arg("-l").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        if tipos.lines().any(|l| l.starts_with("text/plain")) {
            if let Ok(o) = Command::new("wl-paste").arg("-n").output() {
                let _ = std::fs::write(&guardado, o.stdout);
            }
        }
    }
    let minha = format!("{}-{}", std::process::id(), crate::escuta::agora_ms());
    let _ = std::fs::write(&senha, &minha);
    copiar(texto.as_bytes())?;
    std::thread::sleep(std::time::Duration::from_millis(30));
    // Ctrl+V pelo Hyprland, direto à janela: o Ctrl+V do wtype chega ao navegador mas não cola.
    let colou = hypr::despachar(&format!(
        "hl.dsp.send_shortcut({{ mods = \"CTRL\", key = \"v\", window = {} }})",
        hypr::lua_str(&format!("address:{endereco}"))
    ));
    // O programa lê a área logo depois da tecla; a devolução fica para daqui a pouco, em
    // segundo plano (eram 400 ms parados a cada texto digitado).
    std::thread::sleep(std::time::Duration::from_millis(120));
    if let Ok(eu) = std::env::current_exe() {
        let _ = Command::new("setsid").arg("-f").arg(eu).args(["_devolver-area", &minha]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    colou
}

/// `op _devolver-area SENHA`: devolve à área de transferência o que o usuário tinha, se nenhuma
/// colagem mais nova do Otto estiver a caminho.
pub fn devolver_area(minha: &str) -> Result<()> {
    use std::io::Write;
    std::thread::sleep(Duration::from_millis(700));
    let (guardado, senha) = (pasta_estado().join("area-guardada.bin"), pasta_estado().join("area-senha"));
    if std::fs::read_to_string(&senha).unwrap_or_default() != minha {
        return Ok(());
    }
    if let Ok(dados) = std::fs::read(&guardado) {
        let mut f = Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn().context("falta o wl-copy")?;
        f.stdin.take().context("wl-copy sem entrada")?.write_all(&dados)?;
        let _ = f.wait();
    }
    let _ = std::fs::remove_file(&guardado);
    let _ = std::fs::remove_file(&senha);
    Ok(())
}
