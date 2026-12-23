//! Os agentes abertos nos painéis do tuios (Claude Code, Codex…), pelo nome que cada painel
//! tem. Serve para entregar texto ao agente certo sem depender de qual painel está em foco.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::process::Command;

pub struct Agente {
    pub sessao: String,
    pub id: String,
    pub nome: String,
    pub estado: String,
    pub motor: String,
    pub assunto: String,
    pub pasta: String,
    pub em_foco: bool,
    pub quando: u64,
}

fn tuios(args: &[&str]) -> Result<String> {
    let o = Command::new("tuios").args(args).env_remove("TUIOS_PANE_ID").env_remove("TUIOS_SESSION").output().context("não consegui chamar o tuios")?;
    ensure!(o.status.success(), "o tuios recusou: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("").trim());
    Ok(String::from_utf8_lossy(&o.stdout).to_string())
}

pub fn todos() -> Result<Vec<Agente>> {
    let v: Value = serde_json::from_str(&tuios(&["list-sessions", "--json"])?).context("o tuios devolveu uma lista ilegível")?;
    let mut r = Vec::new();
    for s in v.as_array().cloned().unwrap_or_default() {
        let sessao = s["name"].as_str().unwrap_or("").to_string();
        let Ok(t) = tuios(&["list-windows", "-s", &sessao, "--json"]) else { continue };
        let l: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
        for w in l["windows"].as_array().cloned().unwrap_or_default() {
            let texto = |k: &str| w[k].as_str().unwrap_or("").to_string();
            r.push(Agente {
                sessao: sessao.clone(),
                id: texto("window_id"),
                nome: texto("display_name"),
                estado: texto("agent_state"),
                motor: if texto("agent_resumable").is_empty() { texto("foreground_cmd") } else { texto("agent_resumable") },
                assunto: texto("agent_message"),
                pasta: texto("cwd"),
                em_foco: w["focused"] == true && s["attached"] == true,
                quando: w["agent_state_at"].as_u64().unwrap_or(0),
            });
        }
    }
    Ok(r)
}

fn chave(t: &str) -> String {
    crate::apps::normalizar(t).to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

const VAZIAS: [&str; 22] = ["de", "da", "do", "das", "dos", "a", "o", "no", "na", "em", "que", "sobre", "com", "para", "pra", "conversa", "sessao", "painel", "agente", "claude", "code", "codex"];

/// Quanto o painel combina com o que foi dito: o nome pesa mais, depois a pasta em que o
/// agente trabalha e o assunto da última resposta dele.
fn pontos(a: &Agente, pedido: &[String]) -> f64 {
    let (nome, assunto, pasta) = (chave(&a.nome), chave(&a.assunto), chave(&a.pasta));
    let bate = |onde: &str, p: &str| onde.split(' ').any(|w| w == p || (p.len() >= 4 && w.len() >= 4 && (w.starts_with(p) || p.starts_with(w))));
    let mut total = 0.0;
    for p in pedido {
        if bate(&nome, p) {
            total += 3.0;
        } else if bate(&pasta, p) {
            total += 1.5;
        } else if bate(&assunto, p) {
            total += 1.0;
        }
    }
    total
}

/// Escolhe o painel que mais combina com o que foi dito, sem perguntar. O que está em foco
/// ganha quando combina tanto quanto outro; no empate restante, o mais recente. Devolve
/// também os outros candidatos, para dar para corrigir depois.
pub fn resolver(nome: &str) -> Result<(Agente, Vec<String>, &'static str)> {
    let pedido: Vec<String> = chave(nome).split(' ').filter(|p| !p.is_empty() && !VAZIAS.contains(p)).map(str::to_string).collect();
    // Sem identificador o tuios escreveria no painel em foco: esses ficam de fora.
    let mut todos: Vec<Agente> = todos()?.into_iter().filter(|a| a.id.len() >= 8).filter(|a| !a.estado.is_empty() || matches!(a.motor.as_str(), "claude" | "codex")).collect();
    ensure!(!todos.is_empty(), "não há nenhum agente aberto nos painéis do terminal");
    let nota = |a: &Agente| pontos(a, &pedido) + if a.em_foco { 0.4 } else { 0.0 };
    todos.sort_by(|a, b| nota(b).partial_cmp(&nota(a)).unwrap_or(std::cmp::Ordering::Equal).then(b.quando.cmp(&a.quando)));
    let melhor = pontos(&todos[0], &pedido);
    let motivo = if melhor == 0.0 {
        if todos[0].em_foco { "nada no pedido distingue os painéis; fui no que está em foco" } else { "nada no pedido distingue os painéis; fui no mais recente" }
    } else if todos.get(1).is_some_and(|b| pontos(b, &pedido) == melhor) {
        "mais de um painel combina; escolhi o em foco ou o mais recente"
    } else {
        "o nome ou o assunto do painel combina com o pedido"
    };
    let outros = todos.iter().skip(1).map(|a| a.nome.clone()).collect();
    Ok((todos.remove(0), outros, motivo))
}

/// `op agente-qual NOME`: só diz qual painel seria escolhido, sem tocar em nada.
pub fn qual(nome: &str) -> Result<Value> {
    let (a, outros, motivo) = resolver(nome)?;
    Ok(json!({ "ok": true, "agente": a.nome, "estado": a.estado, "motivo": motivo, "outros": outros }))
}

/// `op agentes`
pub fn listar() -> Result<Value> {
    let lista: Vec<Value> = todos()?.iter().map(|a| json!({ "nome": a.nome, "estado": a.estado, "motor": a.motor, "em_foco": a.em_foco, "pasta": a.pasta, "assunto": a.assunto.chars().take(90).collect::<String>() })).collect();
    Ok(json!({ "ok": true, "agentes": lista }))
}

/// `op agente NOME`: põe o foco do tuios nesse painel.
pub fn focar(nome: &str) -> Result<Value> {
    let (a, outros, motivo) = resolver(nome)?;
    tuios(&["focus-window", &a.id, "-s", &a.sessao])?;
    Ok(json!({ "ok": true, "agente": a.nome, "estado": a.estado, "motivo": motivo, "outros": outros }))
}

/// Escreve o texto na caixa do agente, como uma colagem, sem apertar Enter e sem mexer no
/// foco. Confere relendo o painel.
pub fn escrever(nome: &str, texto: &str) -> Result<Value> {
    ensure!(!texto.trim().is_empty(), "não há texto para entregar");
    crate::acao::verificar_pausa()?;
    let (a, outros, motivo) = resolver(nome)?;
    ensure!(!a.estado.starts_with("needs_input"), "o painel \"{}\" está esperando uma resposta do usuário; não escrevi nada nele", a.nome);
    tuios(&["set-buffer", "-b", "otto", texto])?;
    tuios(&["paste-buffer", "-b", "otto", "-d", "-w", &a.id, "-s", &a.sessao])?;
    // O Enter e o "apaga" que vierem depois vão para este painel, não para o que o nome
    // resolver na hora (o foco pode ter mudado no meio).
    let _ = std::fs::write(caminho_entrega(), json!({ "id": a.id, "sessao": a.sessao, "nome": a.nome, "quando_ms": crate::escuta::agora_ms() as u64 }).to_string());
    let junto = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    // A caixa mostra o texto (ou, em colagens grandes, um marcador de "texto colado"). Relê
    // até aparecer, em vez de esperar um tempo fixo.
    let amostra: String = junto(texto).chars().take(24).collect();
    let mut conferido = false;
    for espera in [30u64, 50, 80, 120, 160, 200] {
        std::thread::sleep(std::time::Duration::from_millis(espera));
        let tela = tuios(&["capture-pane", &a.id, "-s", &a.sessao]).unwrap_or_default();
        if junto(&tela).contains(&amostra) || tela.contains("Pasted text") || tela.contains("pasted") {
            conferido = true;
            break;
        }
    }
    if !conferido {
        return Ok(json!({ "ok": false, "agente": a.nome, "conferido": false, "motivo": motivo, "outros": outros,
            "erro": format!("colei no painel \"{}\", mas não vi o texto aparecer na caixa: efeito incerto. NÃO cole de novo; diga ao usuário para olhar o painel.", a.nome) }));
    }
    Ok(json!({ "ok": true, "agente": a.nome, "caracteres": texto.chars().count(), "conferido": conferido, "motivo": motivo, "outros": outros,
        "nota": "O texto está na caixa do agente; nada foi enviado. Diga ao usuário em qual painel ficou. Se era outro, `op agente-limpar` neste e repita com o nome certo." }))
}

/// O Otto deixou texto na caixa de algum agente há menos de `ms`?
pub fn entrega_recente(ms: u64) -> bool {
    std::fs::read_to_string(caminho_entrega()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| v["enviado"] != true)
        .and_then(|v| v["quando_ms"].as_u64())
        .is_some_and(|q| (crate::escuta::agora_ms() as u64).saturating_sub(q) <= ms)
}

fn caminho_entrega() -> std::path::PathBuf {
    crate::acao::pasta_estado().join("ultima-entrega.json")
}

/// O painel que recebeu a última entrega (há menos de cinco minutos), se ainda existe e o
/// nome dito agora não aponta claramente para outro.
fn painel_da_entrega(nome: &str) -> Result<Agente> {
    let (resolvido, _, _) = resolver(nome)?;
    let v: Value = std::fs::read_to_string(caminho_entrega()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let fresca = (crate::escuta::agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) <= 300_000;
    if !fresca || v["id"] == resolvido.id.as_str() {
        return Ok(resolvido);
    }
    let pedido: Vec<String> = chave(nome).split(' ').filter(|p| !p.is_empty() && !VAZIAS.contains(p)).map(str::to_string).collect();
    match todos()?.into_iter().find(|a| v["id"] == a.id.as_str() && v["sessao"] == a.sessao.as_str()) {
        Some(entregue) if pontos(&entregue, &pedido) >= pontos(&resolvido, &pedido) => Ok(entregue),
        _ => Ok(resolvido),
    }
}

/// `op agente-enviar NOME`: Enter no painel.
pub fn enviar(nome: &str) -> Result<Value> {
    crate::acao::verificar_pausa()?;
    let a = painel_da_entrega(nome)?;
    ensure!(!a.estado.starts_with("needs_input"), "o painel \"{}\" está esperando uma resposta do usuário; não apertei nada", a.nome);
    ensure!(crate::envio::terminal_liberado(), "Enter na caixa de um agente manda ele agir, e eu li página do navegador há pouco: pergunte ao usuário se pode enviar para \"{}\"", a.nome);
    tuios(&["send-keys", "Enter", "-w", &a.id, "-s", &a.sessao])?;
    // A entrega saiu: um "sim" que chegar depois não aperta Enter de novo.
    let _ = std::fs::write(caminho_entrega(), json!({ "id": a.id, "sessao": a.sessao, "nome": a.nome, "quando_ms": crate::escuta::agora_ms() as u64, "enviado": true }).to_string());
    Ok(json!({ "ok": true, "agente": a.nome, "enviado": true }))
}

/// `op agente-limpar NOME`: apaga o que está na caixa do agente (Ctrl+U), para desfazer uma
/// entrega no painel errado.
pub fn limpar(nome: &str) -> Result<Value> {
    let a = painel_da_entrega(nome)?;
    ensure!(!a.estado.starts_with("needs_input"), "o painel \"{}\" está esperando uma resposta do usuário; não apertei nada", a.nome);
    // Ctrl+U apaga só a linha do cursor; texto de várias linhas pede uma rodada por linha.
    // Repete (apaga a linha, junta com a de cima) até a caixa parar de mudar.
    let ver = || tuios(&["capture-pane", &a.id, "-s", &a.sessao]).unwrap_or_default();
    let mut antes = ver();
    let (mut rodadas, mut iguais) = (0, 0);
    while rodadas < 40 && iguais < 2 {
        tuios(&["send-keys", "ctrl+u", "-w", &a.id, "-s", &a.sessao])?;
        tuios(&["send-keys", "Backspace", "-w", &a.id, "-s", &a.sessao])?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        let agora = ver();
        iguais = if agora == antes { iguais + 1 } else { 0 };
        antes = agora;
        rodadas += 1;
    }
    if iguais < 2 {
        // O painel não parou de mudar (agente trabalhando): não dá para afirmar que esvaziou.
        return Ok(json!({ "ok": true, "agente": a.nome, "limpo": "incerto", "rodadas": rodadas,
            "nota": "apaguei linha por linha, mas o painel continua mudando; olhe a caixa (op texto) antes de escrever de novo" }));
    }
    Ok(json!({ "ok": true, "agente": a.nome, "limpo": true, "rodadas": rodadas }))
}

/// A sessão do tuios que o usuário tem na tela.
fn sessao_na_tela() -> Result<String> {
    let v: Value = serde_json::from_str(&tuios(&["list-sessions", "--json"])?).context("o tuios devolveu uma lista ilegível")?;
    let l = v.as_array().cloned().unwrap_or_default();
    l.iter().find(|s| s["attached"] == true).or(l.first()).and_then(|s| s["name"].as_str()).map(str::to_string).context("não há sessão do tuios aberta")
}

/// `op secao proxima|anterior|NOME`: troca a seção (área) do tuios sem clicar.
pub fn secao(qual: &str) -> Result<Value> {
    let sessao = sessao_na_tela()?;
    let v: Value = serde_json::from_str(&tuios(&["list-workspaces", "-s", &sessao, "--json"])?).context("o tuios devolveu áreas ilegíveis")?;
    let atual = v["current_workspace"].as_i64().unwrap_or(1);
    // Só as seções com painéis contam para "do lado".
    let com: Vec<(i64, String)> = v["workspaces"].as_array().cloned().unwrap_or_default().iter()
        .filter(|w| w["window_count"].as_i64().unwrap_or(0) > 0 || w["workspace"].as_i64() == Some(atual))
        .map(|w| (w["workspace"].as_i64().unwrap_or(0), w["name"].as_str().unwrap_or("").to_string())).collect();
    ensure!(!com.is_empty(), "não há seções com painéis");
    let i = com.iter().position(|(n, _)| *n == atual).unwrap_or(0);
    let q = chave(qual);
    let alvo = match q.as_str() {
        "proxima" | "seguinte" | "lado" | "direita" | "" => com[(i + 1) % com.len()].clone(),
        "anterior" | "outro lado" | "esquerda" | "volta" => com[(i + com.len() - 1) % com.len()].clone(),
        _ => {
            let pedido: Vec<&str> = q.split(' ').filter(|p| !VAZIAS.contains(p)).collect();
            com.iter().find(|(n, nome)| q == n.to_string() || (!pedido.is_empty() && pedido.iter().all(|p| chave(nome).split(' ').any(|w| w == *p || (p.len() >= 4 && w.starts_with(p))))))
                .cloned().with_context(|| format!("não achei a seção \"{qual}\"; há: {}", com.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")))?
        }
    };
    tuios(&["select-workspace", &alvo.0.to_string(), "-s", &sessao])?;
    let foco = todos()?.into_iter().find(|a| a.em_foco).map(|a| a.nome).unwrap_or_default();
    Ok(json!({ "ok": true, "secao": alvo.1, "numero": alvo.0, "painel_em_foco": foco }))
}

/// `op agente-novo [--pasta DIR] [--nome NOME] "PEDIDO"`: abre um Claude Code num painel novo,
/// já com o pedido, sem digitar nada no terminal.
pub fn novo(args: &[String]) -> Result<Value> {
    crate::acao::verificar_pausa()?;
    let mut a: Vec<String> = args.to_vec();
    let mut opcao = |nome: &str| a.iter().position(|x| x == nome).filter(|i| i + 1 < a.len()).map(|i| { a.remove(i); a.remove(i) });
    let casa = std::env::var("HOME").unwrap_or_default();
    let pasta = opcao("--pasta").map(|p| p.replacen('~', &casa, 1)).unwrap_or_else(|| format!("{casa}/repo"));
    let nome = opcao("--nome");
    let pedido = a.join(" ");
    ensure!(!pedido.trim().is_empty(), "falta o pedido para o agente novo");
    ensure!(std::path::Path::new(&pasta).is_dir(), "a pasta {pasta} não existe");
    let nome = nome.unwrap_or_else(|| pedido.split_whitespace().take(4).collect::<Vec<_>>().join(" "));
    let sessao = sessao_na_tela()?;
    let id = tuios(&["new-window", &nome, "--cwd", &pasta, "-s", &sessao, "--print-id", "--", "bash", "-ic", "exec claude \"$0\"", &pedido])?;
    Ok(json!({ "ok": true, "agente": nome, "id": id.trim(), "pasta": pasta, "nota": "o Claude novo já recebeu o pedido e está em foco" }))
}

/// `op agente-esperar NOME [--ate SEGUNDOS]`: volta quando o agente terminar a resposta (ou
/// pedir algo ao usuário), com o que ele disse. No lugar de `sleep`.
pub fn esperar(args: &[String]) -> Result<Value> {
    let mut a: Vec<String> = args.to_vec();
    let ate = a.iter().position(|x| x == "--ate").filter(|i| i + 1 < a.len()).map(|i| { a.remove(i); a.remove(i) }).and_then(|v| v.parse::<u64>().ok()).unwrap_or(45);
    let alvo = painel_da_entrega(&a.join(" "))?;
    let t = std::time::Instant::now();
    let mut trabalhou = alvo.estado.starts_with("working");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let Some(agora) = todos()?.into_iter().find(|x| x.id == alvo.id && x.sessao == alvo.sessao) else { anyhow::bail!("o painel \"{}\" fechou", alvo.nome) };
        trabalhou |= agora.estado.starts_with("working");
        let parado = !agora.estado.starts_with("working");
        // Recado recém-enviado pode levar um instante para o agente começar.
        if parado && (trabalhou || t.elapsed().as_millis() > 2500) || t.elapsed().as_secs() >= ate {
            let tela = tuios(&["capture-pane", &agora.id, "-s", &agora.sessao]).unwrap_or_default();
            let fim: String = tela.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
            return Ok(json!({ "ok": true, "agente": agora.nome, "estado": agora.estado, "terminou": parado, "esperou_ms": t.elapsed().as_millis() as u64, "resposta": agora.assunto, "tela": fim }));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    fn ag(nome: &str, assunto: &str, foco: bool) -> Agente {
        Agente { sessao: "s".into(), id: nome.into(), nome: nome.into(), estado: "done".into(), motor: "claude-code".into(), assunto: assunto.into(), pasta: "/home/eu/repo".into(), em_foco: foco, quando: 0 }
    }
    #[test]
    fn nome_pesa_mais_que_assunto_e_foco() {
        let pedido = vec!["alexa".to_string()];
        let a = ag("Diretório alexa", "Atualizei o tutorial", false);
        let b = ag("opensky + DeskDive", "falei da alexa ontem", true);
        assert!(pontos(&a, &pedido) > pontos(&b, &pedido) + 0.4);
        assert_eq!(pontos(&ag("santos-tripo", "", false), &["santos".to_string(), "tripo".to_string()]), 6.0);
    }
}
