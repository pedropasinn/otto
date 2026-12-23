//! Os modelos que o Otto pode usar, nos dois motores, e a troca por nome falado.
//! Escolher um modelo escolhe também o motor dele: "usa o Sonnet" volta ao Claude,
//! "usa o Luna" vai para o Codex.
use anyhow::{Result, bail};
use serde_json::{Value, json};

pub struct Modelo {
    pub id: &'static str,
    pub motor: &'static str,
    pub nome: &'static str,
    /// Como o usuário fala e como o ditado costuma escrever.
    pub falas: &'static [&'static str],
}

pub const MODELOS: &[Modelo] = &[
    Modelo { id: "claude-opus-5-6", motor: "claude", nome: "Opus 5.6", falas: &["opus", "opos", "opes"] },
    Modelo { id: "claude-sonnet-5-5", motor: "claude", nome: "Sonnet 5.5", falas: &["sonnet", "sonet", "sonete", "soneto", "sonnets"] },
    Modelo { id: "claude-haiku-5-5", motor: "claude", nome: "Haiku 5.5", falas: &["haiku", "haicai", "raicu", "haicu", "aiku", "hai kai"] },
    Modelo { id: "claude-fable-5-2", motor: "claude", nome: "Fable 5.2", falas: &["fable", "fabula", "feibol", "feible", "fabel"] },
    Modelo { id: "gpt-6.3-astra", motor: "codex", nome: "Astra 6.3", falas: &["astra", "astro", "gpt astra"] },
    Modelo { id: "gpt-6.2-sol", motor: "codex", nome: "Sol 6.2", falas: &["sol", "gpt sol"] },
    Modelo { id: "gpt-6.1-terra", motor: "codex", nome: "Terra 6.1", falas: &["terra", "gpt terra"] },
    Modelo { id: "gpt-6-luna", motor: "codex", nome: "Luna 6", falas: &["luna", "lua", "gpt luna"] },
];

const ESFORCOS: [(&str, &[&str]); 4] = [
    ("low", &["baixo", "rapido", "low", "leve"]),
    ("medium", &["medio", "medium", "normal"]),
    ("high", &["alto", "high", "forte"]),
    ("xhigh", &["maximo", "xhigh", "max", "extra"]),
];

fn chave(t: &str) -> String {
    crate::apps::normalizar(t).to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { ' ' }).collect::<String>().split_whitespace().map(|p| p.trim_matches(['.', '-'])).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Acha o modelo pelo identificador ou pelo nome falado.
pub fn achar(dito: &str) -> Option<&'static Modelo> {
    let d = chave(dito);
    let palavras: Vec<&str> = d.split(' ').collect();
    MODELOS.iter().find(|m| m.id == d).or_else(|| MODELOS.iter().find(|m| m.falas.iter().any(|f| palavras.contains(f) || (f.contains(' ') && d.contains(f)))))
}

fn esforco_dito(dito: &str) -> Option<&'static str> {
    let d = chave(dito);
    let palavras: Vec<&str> = d.split(' ').collect();
    ESFORCOS.iter().find(|(_, f)| f.iter().any(|x| palavras.contains(x))).map(|(e, _)| *e)
}

/// "Usa o Sonnet.", "Troca o modelo para o Luna.", "Muda pro Codex.", "Volta pro Claude.",
/// "Esforço alto.": pedido de trocar modelo, motor ou esforço. Só frase curta e com verbo
/// de troca, para "abre o Claude" ou "o sol está forte" não caírem aqui.
pub fn falada(frase: &str) -> Option<(Option<&'static str>, Option<&'static Modelo>, Option<&'static str>)> {
    let d = chave(frase);
    let palavras: Vec<&str> = d.split(' ').filter(|p| !matches!(*p, "por" | "favor" | "otto" | "agora" | "ai")).collect();
    if palavras.is_empty() || palavras.len() > 8 {
        return None;
    }
    let troca = palavras.iter().any(|p| matches!(*p, "usa" | "use" | "usar" | "troca" | "trocar" | "troque" | "muda" | "mudar" | "mude" | "passa" | "passar" | "volta" | "voltar" | "modelo" | "motor" | "esforco"));
    if !troca {
        return None;
    }
    // Toda palavra da frase tem de ser do assunto. "Passa isso pro Codex" (entregar um texto a
    // um agente) e "usa o soneto do Camões" trocavam de motor e de modelo.
    const LIGA: [&str; 22] = ["o", "a", "os", "para", "pro", "pra", "do", "de", "da", "no", "na", "com", "e", "em", "meu", "seu", "ser", "como", "padrao", "novo", "mais", "gpt"];
    let do_assunto = |p: &str| {
        matches!(p, "usa" | "use" | "usar" | "troca" | "trocar" | "troque" | "muda" | "mudar" | "mude" | "passa" | "passar" | "volta" | "voltar" | "modelo" | "motor" | "esforco" | "codex" | "claude" | "cloud")
            || LIGA.contains(&p)
            || MODELOS.iter().any(|m| m.falas.iter().any(|f| f.split(' ').any(|x| x == p)) || m.nome.to_lowercase().split(' ').any(|x| x == p))
            || ESFORCOS.iter().any(|(_, f)| f.contains(&p))
            || p.chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    if !palavras.iter().all(|p| do_assunto(p)) {
        return None;
    }
    let fala_de_modelo = palavras.iter().any(|p| matches!(*p, "modelo" | "motor" | "esforco"));
    let modelo = achar(&d);
    let motor = if modelo.is_some() { None } else if palavras.contains(&"codex") { Some("codex") } else if palavras.contains(&"claude") || palavras.contains(&"cloud") { Some("claude") } else { None };
    let esforco = (palavras.contains(&"esforco")).then(|| esforco_dito(&d)).flatten();
    // "Sol", "terra", "lua" e "alto" são palavras comuns: só valem com "modelo" na frase.
    let comum = modelo.is_some_and(|m| matches!(m.falas[0], "sol" | "terra" | "luna")) && !palavras.contains(&"luna");
    if comum && !fala_de_modelo {
        return None;
    }
    // "Volta pro Claude" e "usa o Codex" são troca de motor; "abre o Claude" não chega aqui.
    if motor.is_some() && palavras.iter().any(|p| matches!(*p, "janela" | "aba" | "app" | "aplicativo" | "sessao" | "conversa" | "painel" | "code")) {
        return None;
    }
    (modelo.is_some() || motor.is_some() || esforco.is_some()).then_some((motor, modelo, esforco))
}

/// Aplica a troca: grava a preferência e, no Claude, troca na sessão viva com `/model`,
/// sem perder a conversa. Devolve a frase para o usuário.
pub fn aplicar(motor: Option<&str>, modelo: Option<&Modelo>, esforco: Option<&str>) -> Result<String> {
    let cfg = |k: &str, v: &str| crate::hud::comando_config(&[k.to_string(), v.to_string()]);
    let motor = modelo.map(|m| m.motor).or(motor);
    if let Some(m) = motor {
        cfg("motor", m)?;
    }
    let atual = crate::hud::config();
    let no_codex = atual["motor"] == "codex";
    let mut reabrir = false;
    if let Some(m) = modelo {
        cfg(if m.motor == "codex" { "modelo_codex" } else { "modelo" }, m.id)?;
        reabrir = m.motor == "claude";
    }
    if let Some(e) = esforco {
        cfg(if no_codex { "esforco_codex" } else { "esforco" }, e)?;
        reabrir = reabrir || !no_codex;
    }
    if reabrir {
        reabrir_sessao();
    }
    let c = crate::hud::config();
    let (id, esf) = if c["motor"] == "codex" { (c["modelo_codex"].as_str(), c["esforco_codex"].as_str()) } else { (c["modelo"].as_str(), c["esforco"].as_str()) };
    let nome = MODELOS.iter().find(|m| Some(m.id) == id).map(|m| m.nome).unwrap_or(id.unwrap_or("?"));
    let dono = if c["motor"] == "codex" { "Codex" } else { "Claude" };
    let obs = if reabrir { "; reabri a minha sessão, então começo sem o fio da conversa anterior" } else { "" };
    Ok(format!("✓ agora uso {nome}, no {dono}, esforço {}{obs}", esf.unwrap_or("?")))
}

/// O modelo e o esforço do Claude entram na abertura da sessão. Reabre em segundo plano:
/// este processo pode ser o gancho, que roda dentro da sessão que vai fechar. (Trocar com
/// `/model` na sessão viva não serve: ele grava o modelo como padrão de todas as sessões
/// do Claude Code do usuário.)
fn reabrir_sessao() {
    if std::env::var("OP_JANELA_OPERADOR").is_ok() || std::env::var("OP_SEM_TMUX").is_ok() {
        return;
    }
    let eu = std::env::current_exe().map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_string()).unwrap_or_else(|_| "op".into());
    let _ = std::process::Command::new("setsid")
        .args(["-f", "sh", "-c", &format!("sleep 0.4; '{eu}' terminal reiniciar")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// `op modelo [NOME] [ESFORÇO]`: sem argumento, lista; com nome, troca.
pub fn comando(args: &[String]) -> Result<Value> {
    let c = crate::hud::config();
    if args.is_empty() {
        let lista: Vec<Value> = MODELOS.iter().map(|m| json!({ "nome": m.nome, "id": m.id, "motor": m.motor, "diga": m.falas[0] })).collect();
        return Ok(json!({ "ok": true, "motor": c["motor"], "claude": { "modelo": c["modelo"], "esforco": c["esforco"] }, "codex": { "modelo": c["modelo_codex"], "esforco": c["esforco_codex"] }, "modelos": lista }));
    }
    let dito = args.join(" ");
    let modelo = achar(&dito);
    let esforco = args.iter().find_map(|a| ["low", "medium", "high", "xhigh", "max"].into_iter().find(|e| e == a)).or_else(|| if modelo.is_none() { esforco_dito(&dito) } else { None });
    let motor = if modelo.is_none() { ["claude", "codex"].into_iter().find(|m| args.iter().any(|a| a == m)) } else { None };
    if modelo.is_none() && esforco.is_none() && motor.is_none() {
        bail!("não conheço \"{dito}\". Modelos: {}", MODELOS.iter().map(|m| m.falas[0]).collect::<Vec<_>>().join(", "));
    }
    Ok(json!({ "ok": true, "resultado": aplicar(motor, modelo, esforco)? }))
}

#[cfg(test)]
mod testes_troca_por_engano {
    #[test]
    fn frase_de_outro_assunto_nao_troca() {
        for f in ["Passa isso pro Codex.", "Usa o soneto do Camões.", "Muda a janela do Claude de lugar.", "Passa a mensagem pro Claude ali do lado.", "Usa o Codex para revisar esse texto.", "Volta pro Claude Code."] {
            assert!(super::falada(f).is_none(), "{f}");
        }
        for f in ["Usa o Sonnet.", "Troca o modelo para o soneto.", "Muda o modelo pro Astra.", "Volta pro Claude.", "Esforço médio.", "Usa o Haiku, por favor.", "Usa o Luna.", "Passa pro Codex.", "Usa o Opus com esforço alto."] {
            assert!(super::falada(f).is_some(), "{f}");
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn troca_por_fala() {
        let id = |f: &str| falada(f).and_then(|(_, m, _)| m).map(|m| m.id);
        assert_eq!(id("Usa o Sonnet."), Some("claude-sonnet-5-5"));
        assert_eq!(id("Troca o modelo para o soneto, por favor."), Some("claude-sonnet-5-5"));
        assert_eq!(id("Otto, usa o Opus."), Some("claude-opus-5-6"));
        assert_eq!(id("Muda o modelo pro Sol."), Some("gpt-6.2-sol"));
        assert_eq!(id("Usa o Luna."), Some("gpt-6-luna"));
        assert_eq!(falada("Volta pro Claude.").and_then(|(m, _, _)| m), Some("claude"));
        assert_eq!(falada("Usa o Codex.").and_then(|(m, _, _)| m), Some("codex"));
        assert_eq!(falada("Esforço alto.").and_then(|(_, _, e)| e), Some("high"));
        for f in ["Abre o Claude.", "Volta pro Claude Code no Zed.", "Usa o sol como exemplo.", "Volta.", "Pesquisa haiku japonês no Google.", "Cola isso na conversa do Codex."] {
            assert!(falada(f).is_none(), "{f}");
        }
    }
}
