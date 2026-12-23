//! `op gancho`: o hook UserPromptSubmit da sessão do operador no Claude Code.
//!
//! Recebe pelo stdin o JSON do hook (campo `prompt`). Se a frase for um comando direto,
//! executa e BLOQUEIA o envio ao modelo. Se for pedido complexo, deixa seguir, anexando
//! qual é a janela-alvo. O "sim" de uma confirmação só é aceito aqui, vindo do que o
//! usuário enviou, nunca de uma ferramenta chamada pelo modelo.

use crate::acao::pasta_estado;
use crate::escuta::{agora_ms, ler_invocacao};
use crate::{hypr, voz};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use voz_pt::{AgentCmd, Command as Comando, Context as Contexto, parse};

/// Uma confirmação pendente vale por este tempo.
const PRAZO_CONFIRMACAO_MS: u128 = 15_000;
/// A janela-alvo registrada ao apertar a tecla vale por este tempo.
const PRAZO_ALVO_MS: u128 = 120_000;

#[derive(Serialize, Deserialize)]
struct Pendente {
    frase: String,
    janela: Option<String>,
    quando_ms: u128,
}

fn caminho_pendente() -> std::path::PathBuf {
    pasta_estado().join("pendente.json")
}

/// "Vai na seção do lado", "próxima seção", "seção anterior", "abre a seção do portfólio":
/// devolve o que passar ao `op secao`.
pub fn pede_secao(frase: &str) -> Option<String> {
    let n = crate::apps::normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let i = p.iter().position(|x| matches!(*x, "secao" | "sessao" | "secoes"))?;
    if p.len() > 9 || p.iter().any(|x| matches!(*x, "fecha" | "fechar" | "feche" | "cria" | "criar" | "crie" | "nova" | "renomeia" | "renomeie" | "pede" | "fala" | "avisa" | "pergunta" | "pergunte" | "encerrar" | "encerra" | "tinha" | "tem")) {
        return None;
    }
    // "Muda pra seção da direita" troca; "muda o nome da seção" não.
    if p.iter().position(|x| matches!(*x, "muda" | "mude")).is_some_and(|m| !matches!(p.get(m + 1), Some(&"pra") | Some(&"para"))) {
        return None;
    }
    // "Próxima seção do PDF", "seção anterior do formulário": seção de outra coisa.
    if p[i + 1..].windows(2).any(|w| matches!(w[0], "do" | "da" | "no" | "na") && !matches!(w[1], "lado" | "outro" | "direita" | "esquerda" | "tuios" | "terminal" | "twilio" | "frente" | "tras"))
        && p.iter().any(|x| matches!(*x, "proxima" | "seguinte" | "anterior"))
    {
        return None;
    }
    // Antes da palavra "seção" só cabe verbo de ir e enchimento; com direção, a fala inteira.
    const IR: [&str; 46] = [
        "vai", "va", "ir", "troca", "trocar", "muda", "mude", "mudar", "passa", "passar", "volta", "voltar", "clica", "abre", "mostra", "pra", "para", "pro", "na", "no", "a",
        "o", "da", "do", "de", "nessa", "essa", "aquela", "ai", "ali", "la", "agora", "por", "favor", "pode", "tu", "voce", "rapidinho", "otto", "oto", "auto", "alto",
        "oauth", "ei", "opa", "mim",
    ];
    const DIRECAO: [&str; 16] = ["secao", "sessao", "secoes", "proxima", "seguinte", "anterior", "lado", "outro", "direita", "esquerda", "tras", "frente", "tuios", "terminal", "twilio", "tools"];
    if !p[..i].iter().all(|x| IR.contains(x) || DIRECAO.contains(x)) {
        return None;
    }
    let tem_direcao = p.iter().any(|x| matches!(*x, "proxima" | "seguinte" | "anterior" | "lado" | "direita" | "esquerda" | "tras"));
    if tem_direcao && !p.iter().all(|x| IR.contains(x) || DIRECAO.contains(x)) {
        return None;
    }
    let junto = p.join(" ");
    if junto.contains("outro lado") || p.iter().any(|x| matches!(*x, "anterior" | "esquerda" | "tras")) {
        return Some("anterior".into());
    }
    if p.iter().any(|x| matches!(*x, "lado" | "proxima" | "seguinte" | "direita")) {
        return Some("proxima".into());
    }
    let nome: Vec<&str> = p[i + 1..].iter().copied().filter(|x| !matches!(*x, "do" | "da" | "de" | "o" | "a" | "ai" | "ali" | "la" | "por" | "favor" | "agora")).collect();
    (!nome.is_empty()).then(|| nome.join(" "))
}

/// Frase curta que manda parar o trabalho da mesa: "para", "pare esse desenho", "pode parar a
/// mesa", "cancela isso". "Para o Bitola", "para de ouvir" e "manda parar depois" não.
pub fn pede_parar_mesa(frase: &str) -> bool {
    let n = crate::apps::normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    if p.is_empty() || p.len() > 20 {
        return false;
    }
    let Some(i) = p.iter().position(|x| matches!(*x, "para" | "pare" | "parar" | "interrompe" | "interrompa" | "cancela" | "cancele")) else { return false };
    // "Para" como preposição ("manda para ele") vem depois de verbo; como ordem, abre a frase
    // ou vem depois de "pode", "quero que você", "não".
    let antes_ok = p[..i].iter().all(|x| matches!(*x, "otto" | "nao" | "pode" | "eu" | "quero" | "que" | "voce" | "por" | "favor" | "e" | "agora" | "entao" | "opa" | "ei"));
    let depois = &p[i + 1..];
    let alvo = depois.iter().any(|x| matches!(*x, "mesa" | "desenho" | "desenhar" | "isso" | "essa" | "esse" | "tudo" | "ai" | "andamento"));
    antes_ok && (alvo || depois.iter().all(|x| matches!(*x, "por" | "favor" | "otto" | "agora" | "ja")))
}

fn bloquear(mensagem: &str) -> Value {
    json!({ "decision": "block", "reason": mensagem })
}

/// O texto depois de "digita" descreve o que escrever (e onde), em vez de ser o próprio texto?
fn ditado_e_pedido(texto: &str) -> bool {
    let t = format!(" {} ", texto.to_lowercase());
    let comeco = ["a ", "o ", "as ", "os ", "um ", "uma ", "isso", "isto", "esse", "essa", "este", "esta", "aquele", "aquela", "aquilo", "aí", "ali", "lá", "no ", "na ", "para ", "pra ", "de novo"];
    let dentro = [" sem enviar", " não envia", " nao envia", " no meu ", " na minha ", " no whatsapp", " no campo", " na conversa", " na caixa", " para o ", " para a ", " pro ", " pra "];
    comeco.iter().any(|c| t.trim_start().starts_with(c)) || dentro.iter().any(|d| t.contains(d))
}

/// Tira interjeições do começo e conserta nomes que o ditado costuma cortar ("Z" por "Zed").
fn enxugar(frase: &str) -> String {
    const ARRANQUE: [&str; 29] = [
        "maravilha", "beleza", "tranquilo", "opa", "ótimo", "otimo", "perfeito", "show", "legal", "boa", "certo", "ok", "então", "entao", "agora", "otto", "ei", "oi", "olha", "aí", "ai", "bom", "bem", "ah", "eita", "auto", "oto", "alto", "oauth",
    ];
    let mut resto = frase.trim();
    loop {
        let Some((primeira, depois)) = resto.split_once([',', ' ']) else { break };
        if !ARRANQUE.contains(&primeira.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str()) {
            break;
        }
        resto = depois.trim_start_matches([',', ' ']);
    }
    let palavras: Vec<&str> = resto.split(' ').collect();
    let apelidos = apelidos();
    let baixo = |p: &str| crate::apps::normalizar(p.trim_matches(|c: char| !c.is_alphanumeric())).to_lowercase();
    palavras
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let nu = p.trim_matches(|c: char| !c.is_alphanumeric());
            if nu == "Z" || nu.eq_ignore_ascii_case("zê") || nu.eq_ignore_ascii_case("zede") {
                return p.replace(nu, "Zed");
            }
            // Nome de aplicativo que o ditado escreve errado ("grep", "brief" no lugar de Brave):
            // só troca quando vem depois de um verbo de ir ou abrir, para não mexer em "faz um grep".
            if let Some(certo) = apelidos.get(&baixo(p)) {
                let perto = &palavras[i.saturating_sub(5)..i];
                if perto.iter().any(|q| VERBOS_DE_IR.contains(&baixo(q).as_str())) {
                    return p.replace(nu, certo);
                }
            }
            p.to_string()
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" pra mim ", " ")
        .replace(" para mim ", " ")
}

/// A frase inteira é só interjeição ("Hum.", "Ahem.", "Hã? Hmm."): o ditado ouvindo tosse.
fn so_murmurio(frase: &str) -> bool {
    const SONS: [&str; 22] = ["hum", "hmm", "hm", "mm", "mmm", "uh", "uhm", "um", "ah", "ha", "eh", "oh", "ahem", "cof", "aham", "ahn", "an", "ham", "ai", "ui", "tsc", "pff"];
    let n = crate::apps::normalizar(frase).to_lowercase();
    let palavras: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    // Rabicho de frase que o silêncio separou ("Por favor.", "Enfim.", "É, né."): sozinho não
    // pede nada, e mandar ao modelo custa uns cinco segundos de espera à toa.
    const RABICHO: [&str; 16] = ["por", "favor", "enfim", "e", "ne", "ta", "entao", "bom", "sabe", "tipo", "assim", "obrigado", "valeu", "cara", "pois", "ok"];
    let so_rabicho = palavras.len() <= 3 && palavras.iter().all(|p| RABICHO.contains(p) || SONS.contains(p)) && palavras != ["ok"];
    !palavras.is_empty() && ((palavras.len() <= 4 && palavras.iter().all(|p| SONS.contains(p))) || so_rabicho)
}

/// "Pausa o vídeo." → Some(false); "Continua a música." → Some(true). Só a frase inteira:
/// "pausa" sozinho continua sendo o mudo do microfone.
fn midia_falada(frase: &str) -> Option<bool> {
    let n = nucleo(frase);
    let (verbo, resto) = n.split_once(' ')?;
    let coisa = resto.trim_start_matches("o ").trim_start_matches("a ").trim_start_matches("esse ").trim_start_matches("essa ");
    if !matches!(coisa, "video" | "musica" | "som" | "audio" | "filme" | "youtube" | "podcast" | "aula") {
        return None;
    }
    match verbo {
        "pausa" | "pause" | "pausar" | "para" | "pare" | "parar" => Some(false),
        "continua" | "continue" | "continuar" | "toca" | "toque" | "tocar" | "solta" | "despausa" | "retoma" | "play" => Some(true),
        _ => None,
    }
}

/// "Pesquisa aula de análise real no YouTube" → ("youtube", "aula de análise real"). Só com
/// o site dito na frase; "procura", que pede uma resposta, continua indo ao modelo.
fn pesquisa_falada(frase: &str) -> Option<(String, String)> {
    const VERBOS: [&str; 6] = ["pesquisa", "pesquise", "pesquisar", "busca", "busque", "buscar"];
    const SITES: [&str; 7] = ["youtube", "google", "wikipedia", "github", "amazon", "maps", "gmail"];
    const SOLTAS: [&str; 12] = ["no", "na", "em", "la", "ali", "por", "para", "pra", "mim", "favor", "ai", "sobre"];
    let baixo = |p: &str| crate::apps::normalizar(p.trim_matches(|c: char| !c.is_alphanumeric())).to_lowercase();
    let palavras: Vec<&str> = frase.split_whitespace().collect();
    let v = palavras.iter().position(|p| VERBOS.contains(&baixo(p).as_str()))?;
    // Pedido composto ("abre uma aba e pesquisa…", "pesquisa e me diz…") fica com o modelo.
    if palavras[..v].iter().any(|p| !SOLTAS.contains(&baixo(p).as_str()) && !SITES.contains(&baixo(p).as_str()) && !ENCHE_FALA.contains(&baixo(p).as_str())) {
        return None;
    }
    // O site é o que vem antes do verbo ("no YouTube, pesquisa…") ou o que fecha a frase depois
    // de "no/na/em" ("pesquisa Google Maps no YouTube"). Site no meio, com mais pedido depois
    // ("pesquisa X no Google para a próxima seção"), fica com o modelo.
    let e_site = |i: usize| SITES.contains(&baixo(palavras[i]).as_str());
    let fim = palavras.iter().rposition(|p| !SOLTAS.contains(&baixo(p).as_str()) && !ENCHE_FALA.contains(&baixo(p).as_str()) && baixo(p) != "rapidinho")?;
    let s = (0..v).find(|&i| e_site(i)).or_else(|| (e_site(fim) && fim > v + 1 && matches!(baixo(palavras[fim - 1]).as_str(), "no" | "na" | "em")).then_some(fim)).or_else(|| {
        // "Pesquisa no Google teclado sem fio": site logo depois do verbo.
        (v + 2 < palavras.len() && matches!(baixo(palavras[v + 1]).as_str(), "no" | "na" | "em") && e_site(v + 2)).then_some(v + 2)
    })?;
    let site = baixo(palavras[s]);
    let mut termo: Vec<&str> = palavras[v + 1..].iter().enumerate().filter(|(i, _)| v + 1 + i != s).map(|(_, p)| *p).collect();
    while termo.first().is_some_and(|p| SOLTAS.contains(&baixo(p).as_str())) {
        termo.remove(0);
    }
    while termo.last().is_some_and(|p| SOLTAS.contains(&baixo(p).as_str())) {
        termo.pop();
    }
    let termo = termo.join(" ").trim_matches(|c: char| ".,!?".contains(c)).to_string();
    (termo.split_whitespace().count() >= 1 && !termo.contains(" e me ") && !termo.contains(" e abre")).then_some((site, termo))
}

const VERBOS_DE_IR: [&str; 16] =
    ["volta", "voltar", "volte", "vai", "va", "ir", "abre", "abra", "abrir", "entra", "entre", "entrar", "foca", "foque", "troca", "muda"];

fn arquivo_apelidos() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("operador").join("apelidos.json")
}

/// Como o ditado costuma escrever os nomes dos aplicativos: os de fábrica mais os que o
/// Otto aprende com `op apelido ERRADO CERTO` (em ~/.config/operador/apelidos.json).
pub fn apelidos() -> std::collections::BTreeMap<String, String> {
    let mut m: std::collections::BTreeMap<String, String> = [
        ("break", "Brave"), ("breve", "Brave"), ("brief", "Brave"), ("grep", "Brave"), ("greve", "Brave"), ("bravo", "Brave"), ("breiv", "Brave"),
        ("brevi", "Brave"), ("braive", "Brave"), ("brain", "Brave"), ("z", "Zed"), ("zet", "Zed"), ("zad", "Zed"), ("zedi", "Zed"), ("said", "Zed"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    if let Ok(t) = std::fs::read_to_string(arquivo_apelidos()) {
        if let Ok(v) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&t) {
            m.extend(v);
        }
    }
    m
}

/// `op apelido ERRADO CERTO`: ensina que o ditado escreve ERRADO quando o usuário diz CERTO.
pub fn aprender_apelido(errado: &str, certo: &str) -> Result<Value> {
    let chave = crate::apps::normalizar(errado.trim()).to_lowercase();
    anyhow::ensure!(!chave.is_empty() && !chave.contains(' ') && !certo.trim().is_empty(), "use: op apelido PALAVRA_ERRADA NOME_CERTO (a errada é uma palavra só)");
    // Palavras de confirmação, de envio e de controle não viram apelido: trocar o sentido de
    // "sim" ou de "espera" mudaria o que o usuário autoriza.
    const RESERVADAS: [&str; 26] = [
        "sim", "nao", "ok", "pode", "isso", "manda", "mande", "mandar", "envia", "envie", "enviar", "cancela", "cancelar", "espera", "espere", "para", "pare",
        "otto", "confirmo", "confirma", "roda", "executa", "apaga", "compra", "paga", "publica",
    ];
    anyhow::ensure!(chave.chars().count() >= 3 && !RESERVADAS.contains(&chave.as_str()), "\"{errado}\" é palavra de confirmação ou de controle; não vira apelido");
    let arq = arquivo_apelidos();
    let mut m: std::collections::BTreeMap<String, String> = std::fs::read_to_string(&arq).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    m.insert(chave.clone(), certo.trim().to_string());
    if let Some(p) = arq.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(&arq, serde_json::to_string_pretty(&m)?)?;
    Ok(json!({ "ok": true, "aprendido": { chave: certo.trim() } }))
}

/// Tira cortesias e apontamentos ("para mim", "por favor", "ali", "aí") que não mudam o
/// pedido, para a gramática reconhecer "Volta ali no Zed para mim" como "volta no Zed".
/// Só serve para tentar o comando direto; o modelo sempre recebe a frase original.
fn simplificar(frase: &str) -> String {
    const TRECHOS: [&str; 9] = ["por favor", "para mim", "pra mim", "pra gente", "para a gente", "de novo", "novamente", "outra vez", "rapidinho"];
    const MEIO: [&str; 5] = ["ai", "ali", "agora", "la", "break"];
    const PONTAS: [&str; 22] = [
        "entao", "ei", "voce", "pode", "consegue", "tu", "cara", "opa", "so", "ja", "o", "olha", "beleza", "e", "ah", "bom", "certo", "ok", "tambem",
        "mesmo", "otto", "oto",
    ];
    let mut t: String = frase.chars().map(|c| if matches!(c, ',' | '.' | '!' | '?' | ';' | ':') { ' ' } else { c }).collect();
    for trecho in TRECHOS {
        // Compara sem acento nem caixa, corta no texto original (mesmo número de letras).
        loop {
            let n = crate::apps::normalizar(&t);
            let Some(i) = n.match_indices(trecho).map(|(i, _)| i).find(|&i| {
                let antes = n[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
                let depois = n[i + trecho.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
                antes && depois
            }) else {
                break;
            };
            let ini = n[..i].chars().count();
            let fim = ini + trecho.chars().count();
            t = t.chars().enumerate().map(|(k, c)| if k >= ini && k < fim { ' ' } else { c }).collect();
        }
    }
    let n = |p: &str| crate::apps::normalizar(p);
    // "break" é como o ditado escreve Brave.
    let mut p: Vec<String> =
        t.split_whitespace().filter(|w| !MEIO[..4].contains(&n(w).as_str())).map(|w| if n(w) == "break" { "Brave".to_string() } else { w.to_string() }).collect();
    while p.len() > 1 && PONTAS.contains(&n(&p[0]).as_str()) {
        p.remove(0);
    }
    while p.len() > 1 && n(&p[p.len() - 1]) != "o" && PONTAS.contains(&n(&p[p.len() - 1]).as_str()) {
        p.pop();
    }
    p.join(" ")
}

fn seguir(contexto: &str) -> Value {
    json!({ "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "additionalContext": contexto } })
}

fn sim_ou_nao(frase: &str) -> Option<bool> {
    match parse(frase, &Contexto::default()) {
        Some(Comando::Agent(AgentCmd::Yes)) => Some(true),
        Some(Comando::Agent(AgentCmd::No)) => Some(false),
        _ => None,
    }
}

// ---- Desligar, mudo e retomar, do jeito que o usuário fala ----

/// Palavras que não mudam o pedido: "e pode desligar você, por favor" é "desligar".
const ENCHE_FALA: [&str; 30] = [
    "e", "pode", "por", "favor", "voce", "tu", "otto", "oto", "auto", "alto", "oauth", "agora", "ai", "entao", "ja", "o", "a", "ei", "opa",
    "olha", "cara", "so", "ok", "beleza", "tambem", "nao", "ta", "bom", "pra", "mim",
];

fn nucleo(trecho: &str) -> String {
    crate::apps::normalizar(trecho)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty() && !ENCHE_FALA.contains(p))
        .collect::<Vec<_>>()
        .join(" ")
}

/// "Para de ouvir", "pode desligar": fecha o microfone da conversa contínua. Não pausa nada.
fn pede_desligar(frase: &str) -> bool {
    pede_desligar_com(frase, pergunta_no_ar())
}

/// "Pode desligar" sozinho só vale com o nome dele na frase ou sem pergunta no ar.
fn pede_desligar_com(frase: &str, pergunta: bool) -> bool {
    let livre = chamou(frase) || !pergunta;
    if desligar_em(frase, livre) {
        return true;
    }
    // No fim de uma fala maior só vale a despedida ("…, pode parar", "…, até mais"). "Na chamada,
    // desliga o microfone" fala de outro microfone; só desliga se for a fala inteira.
    let despedida = |o: &str| matches!(nucleo(o).as_str(), "parar" | "para" | "pare" | "parar por aqui" | "para por aqui" | "ate mais" | "ate logo" | "tchau");
    let outras: Vec<&str> = frase.split(['.', '!', '?', ';', ',']).map(str::trim).filter(|t| !t.is_empty()).collect();
    oracoes(frase).skip(1).any(|o| despedida(&o) || (desligar_em(&o, livre) && outras.iter().all(|t| desligar_em(t, livre) || matches!(nucleo(t).as_str(), "" | "outro" | "agora"))))
}

/// O pedido pode vir no fim de uma fala: "Eu já encontrei aqui, pode parar." Só a fala inteira
/// ou a última oração: em "Espera, abre uma aba" e "Para, Bitola" o comando é outro.
fn oracoes(frase: &str) -> impl Iterator<Item = String> + '_ {
    // Depois da oração do comando só pode vir enchimento ("por favor") ou o nome dele.
    let vazio = |t: &str| matches!(nucleo(t).as_str(), "" | "outro" | "agora");
    let partes: Vec<String> = frase.split(['.', '!', '?', ';', ',']).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
    let fim = partes.iter().rposition(|t| !vazio(t)).map_or(0, |i| i);
    std::iter::once(frase.to_string()).chain(partes.into_iter().skip(fim))
}

/// A fala tem a palavra de um comando, mas não é uma ordem simples: negação ("não pausa o
/// vídeo"), pergunta ("tá flutuando?"), correção ("quer dizer", "esquece"), dois pedidos numa
/// fala ("pesquisa X e me diz o mais barato") ou "para mim". Essas vão ao modelo: resolver
/// direto faria o contrário do pedido ou só a metade dele.
pub fn nao_e_ordem_simples(frase: &str) -> bool {
    let n = crate::apps::normalizar(frase).to_lowercase();
    let todas: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    // Sem o arranque ("Opa,", "Otto,", "por favor,"): o que importa é como o pedido começa.
    const SOLTAS: [&str; 24] = [
        "por", "favor", "gentileza", "opa", "ei", "o", "ai", "agora", "entao", "bem", "bom", "boa", "beleza", "olha", "ora", "otto", "oto", "auto", "alto", "oauth", "otho",
        "rapidinho", "obrigado", "obrigadao",
    ];
    let comeco = todas.iter().position(|x| !SOLTAS.contains(x)).unwrap_or(todas.len());
    let p = &todas[comeco..];
    if p.is_empty() {
        return false;
    }
    let junto = format!(" {} ", p.join(" "));
    // Ditado: o texto pode ter qualquer palavra. Mas "digita o lembrete, para de ouvir" não é mudo.
    if matches!(p[0], "digita" | "digite" | "escreve" | "escreva") {
        return false;
    }
    // Pergunta de verdade começa com interrogativo, com ou sem "?". "Pode fechar a aba?" é pedido.
    let interrogativo = matches!(p[0], "como" | "qual" | "quais" | "onde" | "quem" | "quanto" | "quantos" | "quantas" | "que")
        || junto.starts_with(" por que ")
        || junto.starts_with(" o que ")
        || junto.starts_with(" me explica ")
        || junto.starts_with(" voce sabe ")
        || junto.starts_with(" da pra saber ")
        || junto.starts_with(" e se ");
    let pergunta = interrogativo || (frase.trim_end().ends_with('?') && matches!(p[0], "ta" | "esta" | "tem" | "sera" | "e" | "foi" | "ficou" | "isso" | "modelo" | "esforco"));
    // "Para mim." e "para mim, ficou bom" são opinião; "para mim, fecha a janela" é pedido.
    let para_mim = (junto.starts_with(" para mim ") || junto.starts_with(" pra mim "))
        && p.get(2).is_none_or(|x| matches!(*x, "ficou" | "ta" | "esta" | "e" | "parece" | "tanto" | "serve" | "basta" | "chega" | "ok"));
    let negacao = [" nao ", " nem ", " nada de ", " jamais ", " nunca ", " proibido ", " evita ", " evite ", " deixa de ", " dispensa ", " sem ir ", " quer dizer ", " esquece ", " mas "]
        .iter()
        .any(|c| junto.contains(c));
    // Condição, pedido para depois e relato do que outro disse.
    let condicao = matches!(p[0], "se" | "caso" | "quando" | "assim" | "daqui" | "depois" | "amanha" | "desde" | "enquanto")
        || [" mais tarde ", " so se ", " na duvida ", " em caso de ", " no fim ", " ao acabar ", " disse ", " pediu ", " falou ", " dizia ", " comentou ", " mandou ", " aspas ", " em voz alta "]
            .iter()
            .any(|c| junto.contains(c))
        || junto.ends_with(" antes ")
        || junto.ends_with(" primeiro ")
        || junto.ends_with(" depois ");
    // "e" seguido de verbo de pedido: segundo pedido na mesma fala.
    let dois = p.windows(2).skip(1).any(|w| {
        w[0] == "e"
            && matches!(
                w[1],
                "me" | "abre" | "abra" | "confere" | "confira" | "compra" | "compre" | "diz" | "diga" | "fala" | "manda" | "mande" | "envia" | "fecha" | "feche"
                    | "ve" | "veja" | "mostra" | "clica" | "clique" | "salva" | "copia" | "cola" | "baixa" | "le" | "leia" | "coloca" | "poe" | "volta" | "vai" | "faz"
                    | "escreve" | "digita" | "pesquisa" | "procura" | "responde" | "resume" | "ai" | "entao"
            )
    });
    pergunta || para_mim || negacao || condicao || dois
}

/// A fala começa por "digita" ou "escreve": o resto é texto, não comando de mudo nem de seção.
pub fn comeca_ditado(frase: &str) -> bool {
    let n = crate::apps::normalizar(frase).to_lowercase();
    n.split(|c: char| !c.is_alphanumeric()).find(|x| !x.is_empty()).is_some_and(|x| matches!(x, "digita" | "digite" | "escreve" | "escreva" | "pesquisa" | "pesquise" | "busca" | "procura"))
}

fn desligar_em(trecho: &str, livre: bool) -> bool {
    matches!(
        nucleo(trecho).as_str(),
        "parar" | "para" | "pare" | "parar por aqui" | "para por aqui" | "ate mais" | "ate logo" | "tchau" | "encerrar sessao" | "encerra sessao"
            | "encerrar a sessao" | "encerra a sessao" | "encerra conversa" | "encerrar conversa" | "desliga escuta" | "desligar escuta" | "desliga microfone"
            | "desligar microfone" | "desligar audio" | "desliga audio" | "desligar o audio" | "desliga o audio"
    ) || (livre && matches!(nucleo(trecho).as_str(), "desligar" | "desliga" | "desligue"))
}

/// O Otto acabou de perguntar algo ou há uma prévia esperando: "pode desligar" pode ser a
/// resposta (desligar um aparelho, uma opção), e aí quem decide é o modelo.
fn pergunta_no_ar() -> bool {
    if crate::envio::pendente().is_some() {
        return true;
    }
    let Ok(t) = std::fs::read_to_string(pasta_estado().join("historico.jsonl")) else { return false };
    t.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()).is_some_and(|v| {
        v["quem"] == "otto"
            && v["frase"] == "(resposta)"
            && v["resultado_inteiro"].as_str().or(v["resultado"].as_str()).is_some_and(|r| r.trim_end().ends_with('?'))
            && (agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) < 90_000
    })
}

/// "Fica no mudo", "pausa": para de ouvir e de agir até o usuário falar com ele de novo.
fn pede_mudo(frase: &str) -> bool {
    // A fala inteira, ou várias orações que são todas mudo ou enchimento ("Muta, por favor.
    // Para de ouvir agora."). "No Zoom, muta" e "se der, fica no mudo" são outra coisa.
    let limpa = crate::apps::normalizar(frase).to_lowercase().replace("rapidinho", "").replace("um instante", "").replace("um pouquinho", "");
    let frase = limpa.as_str();
    let partes: Vec<&str> = frase.split(['.', '!', '?', ';', ',']).map(str::trim).filter(|t| !t.is_empty()).collect();
    mudo_em(frase) || (partes.iter().any(|t| mudo_em(t)) && partes.iter().all(|t| mudo_em(t) || matches!(nucleo(t).as_str(), "" | "outro" | "agora" | "rapidinho")))
}

fn mudo_em(trecho: &str) -> bool {
    matches!(
        nucleo(trecho).as_str(),
        "fica no mudo" | "ficar no mudo" | "fica mudo" | "ficar mudo" | "mudo" | "no mudo" | "fica em silencio" | "silencio" | "fica quieto"
            | "para de ouvir" | "parar de ouvir" | "pare de ouvir" | "para de me ouvir" | "parar de me ouvir" | "pare de me ouvir" | "muta" | "mutar"
            | "mute" | "pausa" | "pause" | "pausar" | "espera" | "espere" | "espera um pouco" | "espere um pouco" | "espera um pouquinho"
            | "espera um minuto" | "um minuto" | "um momento" | "espera um momento"
            | "1 minuto" | "1 momento" | "1 minutinho" | "um minutinho" | "espera 1 minuto" | "espera 1 pouco" | "1 segundo" | "um segundo" | "espera ai"
            | "um segundinho" | "1 segundinho" | "me da um minuto" | "me da 1 minuto" | "me da um segundo" | "me da 1 segundo"
    )
}

/// O usuário chamou o Otto pelo nome (o ditado escreve "Oto", "Auto", "Alto", "OAuth").
fn chamou(frase: &str) -> bool {
    crate::apps::normalizar(frase).split(|c: char| !c.is_alphanumeric()).any(|p| matches!(p, "otto" | "oto" | "auto" | "alto" | "oauth"))
}

/// Pedido de retomar em qualquer ponto da fala ("Não, retoma.", "Retoma. Abre o navegador").
/// Devolve o que veio depois dele, que ainda precisa ser atendido.
fn pede_retomar(frase: &str) -> Option<String> {
    const VOLTA: [&str; 20] = [
        "retomo", "retorna", "retornar", "voltou", "volte", "sai da pausa", "retoma", "retomar", "retome", "continua", "continuar", "volta", "voltar", "voltei", "sai do mudo", "sair do mudo", "volta ouvir",
        "volta me ouvir", "despausa", "acorda",
    ];
    let trechos: Vec<&str> = frase.split(['.', '!', '?', ';', ',']).map(str::trim).filter(|t| !t.is_empty()).collect();
    for (i, t) in trechos.iter().enumerate() {
        let n = nucleo(t);
        if VOLTA.contains(&n.as_str()) {
            return Some(trechos[i + 1..].join(", "));
        }
        // "Retoma e abre o navegador": o pedido vem na mesma oração.
        if let Some(depois) = n.strip_prefix("retoma ").or_else(|| n.strip_prefix("retomar ")) {
            let resto = [depois.to_string(), trechos[i + 1..].join(", ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            return Some(resto);
        }
    }
    None
}

/// Texto curto do que foi feito, para aparecer no terminal do operador.
fn resumo(r: &Value) -> String {
    let passos = r["passos"].as_array().cloned().unwrap_or_default();
    let falha = passos.iter().find(|p| p["ok"] != true);
    match falha {
        Some(p) => format!("✗ falhou: {} ({})", p["comando"].as_str().unwrap_or(""), p["erro"].as_str().unwrap_or("")),
        None => format!("✓ feito em {} ms", r["ms_total"]),
    }
}

pub fn gancho() -> Result<Value> {
    let mut entrada = String::new();
    std::io::stdin().read_to_string(&mut entrada)?;
    let v: Value = serde_json::from_str(&entrada).unwrap_or(Value::Null);
    let frase = v["prompt"].as_str().unwrap_or("").trim().to_string();
    if !crate::motor::codex() {
        // Erro no gancho com o Claude: sair com erro deixaria o pedido passar sem contexto e
        // sem aviso. O pedido segue, mas o modelo e o usuário ficam sabendo.
        return Ok(processar(frase.clone(), false, false).unwrap_or_else(|e| {
            let motivo = format!("{e:#}");
            crate::hud::mostrar("falhou", &frase, &format!("✗ gancho: {motivo}"));
            json!({ "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "additionalContext": format!("Nota: o gancho do Otto falhou neste pedido ({motivo}). Não há captura nova nem autorização de envio: confira a tela com `op ver` antes de agir e não envie nada sem perguntar.") } })
        }));
    }
    // O Claude é só o ouvido. Inclusive com erro ou entrada vazia, nunca liberar o prompt.
    let r = processar(frase.clone(), true, false).unwrap_or_else(|e| {
        let motivo = format!("✗ {e:#}");
        crate::hud::mostrar("falhou", &frase, &motivo);
        bloquear(&motivo)
    });
    Ok(if r["decision"] == "block" { r } else { bloquear("(ignorado)") })
}

/// Texto do celular já vem transcrito e espera a resposta do próprio pedido.
pub fn celular(frase: &str) -> Result<String> {
    let r = processar(frase.into(), true, true)?;
    Ok(r["reason"].as_str().unwrap_or("Não obtive resposta.").to_string())
}

fn processar(mut frase: String, codex: bool, celular: bool) -> Result<Value> {
    let t0 = agora_ms() as u64;
    let id = format!("{t0}-{}-{:?}", std::process::id(), std::thread::current().id());
    // O silêncio de 0,9 s às vezes corta a frase em duas ("Procura uma foto minha aí." /
    // "de perfil do WhatsApp."). Pedaço que chega logo depois e começa em minúscula é a
    // continuação: as liberações valem para a frase inteira, e o modelo é avisado.
    let arq_fala = pasta_estado().join("ultima-fala.json");
    let anterior = std::fs::read_to_string(&arq_fala).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| t0.saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) <= 8000)
        .and_then(|v| v["frase"].as_str().map(str::to_string))
        .filter(|_| !celular && frase.chars().next().is_some_and(|c| c.is_lowercase()));
    let _ = std::fs::write(&arq_fala, json!({ "quando_ms": t0, "frase": frase }).to_string());
    let mut r = decidir(&mut frase, codex)?;
    // "Manda", "envia": a mensagem deste pedido sai sem a pergunta. "Escreve": pergunta depois.
    if r.get("hookSpecificOutput").is_some() {
        let inteira = anterior.as_ref().map(|a| format!("{a} {frase}")).unwrap_or_else(|| frase.clone());
        let manda = crate::envio::pede_envio(&inteira);
        crate::envio::autorizar_direto(manda, &inteira);
        crate::envio::autorizar_terminal(&inteira);
        crate::envio::autorizar_formulario(&inteira);
        if let Some(a) = &anterior {
            let c = r["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_string();
            r["hookSpecificOutput"]["additionalContext"] = json!(format!("Continuação: o silêncio cortou a fala do usuário em duas. A frase inteira é: \"{a} {frase}\". Trate como um pedido só; se já começou a primeira metade, ajuste o que está fazendo em vez de responder duas vezes.\n{c}"));
        }
        let frase = inteira;
        let c = r["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_string();
        r["hookSpecificOutput"]["additionalContext"] = json!(if manda {
            format!("Envio: o usuário mandou enviar nesta fala. Se for mensagem, use `--enviar` (`op mensagem --para … \"…\" --enviar` ou `op previa --para … --enviar`): sai sem perguntar. Vale uma mensagem.\n{c}")
        } else if crate::envio::pede_a_agente(&frase) {
            format!("Recado a um agente: o usuário mandou pedir ou falar. Escreva no painel e rode `op agente-enviar` em seguida, sem perguntar; o envio está liberado nesta fala.\n{c}")
        } else {
            c
        });
    }
    let destino = if r.get("hookSpecificOutput").is_some() { "modelo" } else if r["reason"].as_str().is_some_and(|m| m.starts_with('(')) { "ignorado" } else { "direto" };
    crate::tempo::marcar_em(t0, "gancho", json!({
        "dur": (agora_ms() as u64).saturating_sub(t0), "destino": destino,
        "frase": frase.chars().take(120).collect::<String>(), "pedido": id,
        "motor": if codex { "codex" } else { "claude" }, "celular": frase.starts_with("[do celular")
    }));
    // O ditado costuma ouvir "Otto" como "OAuth"; avisa o modelo, que recebe o texto original.
    let r = if r.get("hookSpecificOutput").is_some() && nome_trocado(&frase) {
        let mut r = r;
        let c = r["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_string();
        r["hookSpecificOutput"]["additionalContext"] =
            json!(format!("Nota: \"OAuth\", \"Oto\" ou \"Auto\" na frase é o ditado errando o seu nome, Otto.\n{c}"));
        r
    } else {
        r
    };
    // Pedido atendido sem o modelo: o Claude Code devolve a frase à caixa de texto. Na escuta
    // contínua ela ficava lá e entrava no começo do pedido seguinte ("Abre o Zed agora. Procura…").
    if (codex || r["decision"] == "block") && !frase.starts_with("[do celular") && crate::sessao::ativa()
        && std::env::var_os("OP_SEM_TMUX").is_none() && std::env::var_os("OP_JANELA_OPERADOR").is_none()
    {
        let _ = std::process::Command::new("setsid").args(["-f", "sh", "-c", "sleep 0.3; tmux -L otto send-keys -t otto C-u"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
    // Publica no indicador da barra o que foi entendido e o que aconteceu.
    match r["reason"].as_str() {
        Some(m) if m.starts_with('(') => {}
        Some(m) if m.starts_with('✓') || m.starts_with('▶') => crate::hud::mostrar("feito", &frase, m),
        Some(m) if m.starts_with('✗') => crate::hud::mostrar("falhou", &frase, m),
        Some(m) if m.starts_with('⏸') => crate::hud::mostrar("pausado", &frase, m),
        Some(m) if m.ends_with('?') => crate::hud::mostrar("pergunta", &frase, m),
        Some(m) => crate::hud::mostrar("feito", &frase, m),
        None if r.get("hookSpecificOutput").is_some() => crate::hud::mostrar("pensando", &frase, ""),
        None => {}
    }
    if codex && let Some(contexto) = r["hookSpecificOutput"]["additionalContext"].as_str() {
        return match crate::motor::pedir(&id, &frase, contexto, celular) {
            Ok(resposta) => Ok(bloquear(&resposta)),
            Err(e) => {
                let m = format!("✗ {e:#}");
                crate::hud::mostrar("falhou", &frase, &m);
                historico("otto", "(resposta)", &m);
                crate::tempo::marcar("resposta", json!({"pedido": id, "motor":"codex", "estado":"falhou", "via":"erro", "texto":m}));
                Ok(bloquear(&m))
            }
        };
    }
    Ok(r)
}

fn decidir(frase: &mut String, codex: bool) -> Result<Value> {
    if frase.is_empty() || frase.starts_with('/') {
        return Ok(json!({}));
    }
    // Tosse, pigarro e murmúrio que o ditado transformou em palavra: não é pedido.
    if so_murmurio(&frase) && !pergunta_no_ar() {
        return Ok(bloquear("(ruído)"));
    }
    std::fs::create_dir_all(pasta_estado())?;

    // A mesma frase da mesma fala chegando de novo (Enter repetido) não faz efeito duas vezes.
    let agora = agora_ms();
    let inv_id = ler_invocacao().map(|i| i.id).unwrap_or_default();
    let caminho_ultima = pasta_estado().join("ultima.json");
    if let Some(u) = std::fs::read_to_string(&caminho_ultima).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        let mesma = u["invocacao"] == json!(inv_id) && u["frase"] == json!(frase);
        let recente = agora.saturating_sub(u["quando_ms"].as_u64().unwrap_or(0) as u128) < 3_000;
        if mesma && recente {
            return Ok(bloquear("(repetido; ignorado)"));
        }
        // No modo sessão a escuta não para: o comando bloqueado volta para a caixa e a frase
        // seguinte chega colada nele. Tira o que já foi tratado.
        let anterior = u["frase"].as_str().unwrap_or("");
        let dentro_do_prazo = agora.saturating_sub(u["quando_ms"].as_u64().unwrap_or(0) as u128) < 120_000;
        if dentro_do_prazo && !frase.starts_with("[do celular") && !anterior.is_empty() && frase.len() > anterior.len() && frase.starts_with(anterior) {
            std::fs::write(&caminho_ultima, json!({ "invocacao": inv_id, "frase": frase, "quando_ms": agora as u64 }).to_string())?;
            *frase = frase[anterior.len()..].trim().to_string();
            return decidir_frase(frase.clone(), codex);
        }
    }
    std::fs::write(&caminho_ultima, json!({ "invocacao": inv_id, "frase": frase, "quando_ms": agora as u64 }).to_string())?;
    decidir_frase(frase.clone(), codex)
}

/// `op rota "FRASE"`: para onde a fala iria, sem executar nada. Supõe a escuta contínua ligada,
/// nenhuma pergunta no ar e a mesa parada; serve para testar frases em massa.
pub fn rota_a_seco(original: &str) -> Value {
    let rota = |r: &str, o: &str| json!({ "rota": r, "o_que": o });
    if so_murmurio(original) {
        return rota("descartar", "ruído");
    }
    if nao_e_ordem_simples(original) {
        return rota("modelo", "não é ordem simples");
    }
    let original_inteira = original;
    let ditado = comeca_ditado(original_inteira);
    if !ditado && let Some(q) = pede_secao(original) {
        return rota("direto", &format!("seção {q}"));
    }
    if !ditado && pede_mudo(original) {
        return rota("direto", "fecha o microfone");
    }
    if !ditado && pede_desligar(original) {
        return rota("direto", "desliga a escuta");
    }
    let frase = enxugar(original);
    let frase = if voz::voz(&frase, false, true).is_ok_and(|r| r["tipo"] == "modelo") {
        let simples = enxugar(&simplificar(original));
        let curto = simples.split_whitespace().count() <= 6;
        if curto && simples != frase && voz::voz(&simples, false, true).is_ok_and(|r| matches!(r["tipo"].as_str(), Some("direto" | "confirmar"))) {
            simples
        } else {
            original.to_string()
        }
    } else {
        frase
    };
    if crate::modelos::falada(&frase).is_some() {
        return rota("direto", "troca de modelo");
    }
    if let Some(t) = midia_falada(&frase) {
        return rota("direto", if t { "toca" } else { "pausa a mídia" });
    }
    if let Some((site, termo)) = pesquisa_falada(&frase) {
        return rota("direto", &format!("pesquisa {termo} em {site}"));
    }
    match voz::voz(&frase, false, true) {
        Ok(r) => {
            let tipo = r["tipo"].as_str().unwrap_or("modelo").to_string();
            let o = r["comandos"][0].as_str().or(r["pergunta"].as_str()).unwrap_or("").to_string();
            if o.strip_prefix("wtype -- ").is_some_and(ditado_e_pedido) {
                return rota("modelo", "ditado que é pedido");
            }
            rota(if tipo == "modelo" { "modelo" } else if tipo == "resposta" { "resposta" } else { "direto" }, &format!("{tipo} {o}"))
        }
        Err(e) => rota("erro", &format!("{e:#}")),
    }
}

fn decidir_frase(frase: String, codex: bool) -> Result<Value> {
    let do_celular = frase.starts_with("[do celular");
    let bloqueada = codex && frase.starts_with("[do celular (");
    // Pedido vindo do celular: a marca fica para o modelo, mas não atrapalha a gramática.
    let mut frase = match frase.strip_prefix("[do celular").and_then(|r| r.split_once("] ")) {
        Some((_, resto)) => resto.trim().to_string(),
        None => frase,
    };

    if bloqueada {
        if pasta_estado().join("pausa").exists() {
            return Ok(bloquear("⏸ Freio ligado. Solte no painel do Otto."));
        }
        historico("voce", &frase, "(foi para o modelo)");
        return Ok(seguir(&format!("Tela bloqueada. Só tarefas de fundo.\n{}", crate::tentaculo::para_contexto())));
    }
    let ativa = hypr::janela_ativa().ok().flatten();
    let ativa_end = ativa.as_ref().map(|j| j.address.clone());

    // Freio (botão no painel do Otto na barra): sai pelo painel ou com um pedido de voltar.
    let pausa = pasta_estado().join("pausa");
    if pausa.exists() {
        match pede_retomar(&frase) {
            None => {
                let m = "⏸ Freio ligado. Solte no painel do Otto ou diga \"retoma\".";
                historico("voce", &frase, m);
                return Ok(bloquear(m));
            }
            Some(resto) => {
                let _ = std::fs::remove_file(&pausa);
                if nucleo(&resto).split_whitespace().count() < 2 {
                    historico("voce", &frase, "▶ voltei");
                    return Ok(bloquear("▶ voltei"));
                }
                frase = resto;
            }
        }
    }
    // "Para o desenho", "para a mesa", "pode parar isso aí": com a mesa trabalhando, para na
    // hora, sem passar pelo modelo.
    if crate::mesa::ocupada() && pede_parar_mesa(&frase) {
        let m = match crate::mesa::comando(&["parar".to_string()]) {
            Ok(_) => "■ parei o que eu fazia na mesa".to_string(),
            Err(e) => format!("✗ não consegui parar a mesa: {e:#}"),
        };
        historico("voce", &frase, &m);
        return Ok(bloquear(&m));
    }
    // "Pode enviar", "sim, né": há um recado meu parado na caixa de um agente. Sai na hora,
    // sem passar pelo modelo.
    if crate::agentes::entrega_recente(180_000) && crate::envio::pendente().is_none() && crate::envio::confirmacao(&frase, "") == crate::envio::Resposta::Sim {
        crate::envio::autorizar_terminal(&frase);
        let m = match crate::agentes::enviar("") {
            Ok(v) => format!("✓ enviei para {}", v["agente"].as_str().unwrap_or("o agente")),
            Err(e) => format!("✗ não enviei: {e:#}"),
        };
        historico("voce", &frase, &m);
        return Ok(bloquear(&m));
    }
    // "Vai na seção do lado", "seção do portfólio": troca a seção do terminal sem modelo.
    let simples = !nao_e_ordem_simples(&frase) && !comeca_ditado(&frase);
    if simples
        && let Some(qual) = pede_secao(&frase)
        && let Ok(v) = crate::agentes::secao(&qual)
    {
        let m = format!("✓ seção {}{}", v["secao"].as_str().unwrap_or(""), v["painel_em_foco"].as_str().filter(|p| !p.is_empty()).map(|p| format!(", painel {p}")).unwrap_or_default());
        historico("voce", &frase, &m);
        return Ok(bloquear(&m));
    }
    // "Espera, não manda", "cancela": com envio a caminho, isso segura o envio. Vem antes do
    // mudo: "espera" fechava o microfone e a mensagem seguia.
    if crate::envio::envio_a_caminho() && crate::envio::segura_envio(&frase) {
        let havia_previa = crate::envio::pendente().is_some();
        crate::envio::descartar();
        crate::envio::autorizar_direto(false, "");
        if !havia_previa {
            // O modelo ainda está preparando a mensagem: para ele.
            crate::motor::interromper();
            if let Ok(j) = crate::escuta::janela_operador() {
                let _ = crate::escuta::mandar_tecla("", "Escape", &j);
            }
        }
        let m = "✓ segurei: nada foi enviado. O texto, se já estava escrito, continua no campo.";
        historico("voce", &frase, m);
        return Ok(bloquear(m));
    }
    // "Pare de ouvir", "pausa, Otto", "espera um pouco": o mesmo que a tecla 9 (só fecha o
    // microfone da escuta contínua). Fora dela, essas frases seguem o caminho normal.
    if simples && pede_mudo(&frase) && crate::sessao::ativa() {
        let _ = crate::sessao::mudo(Some(true));
        historico("voce", &frase, "microfone fechado");
        return Ok(bloquear("(microfone fechado)"));
    }
    // "Pode parar", "até mais, Otto", "encerrar sessão": o mesmo que desligar pelo 5: para
    // de ouvir e interrompe o que estiver fazendo.
    if simples && pede_desligar(&frase) {
        let ouvia = crate::sessao::ativa();
        let _ = crate::sessao::parar();
        crate::motor::interromper();
        if let Ok(j) = crate::escuta::janela_operador() {
            let _ = crate::escuta::mandar_tecla("", "Escape", &j);
        }
        let m = if ouvia { "✓ parei de ouvir" } else { "✓ parei" };
        historico("voce", &frase, m);
        return Ok(bloquear(m));
    }

    // Prévia de envio esperando resposta: só uma confirmação inteira envia, e é aqui que
    // o envio acontece. Qualquer outra fala derruba a prévia.
    if let Some(p) = crate::envio::pendente() {
        use crate::envio::Resposta;
        match crate::envio::confirmacao(&frase, &p.para) {
            // Pelo celular o usuário confirma por texto ou pelo botão, como sempre; na mesa, a
            // confirmação precisa vir de uma fala depois da prévia.
            Resposta::Sim if !do_celular && !p.fala_posterior() => {
                let m = "Confirme por voz com o microfone do Otto para enviar.";
                historico("voce", &frase, m);
                return Ok(bloquear(m));
            }
            Resposta::Sim => {
                let m = crate::envio::enviar(&p).unwrap_or_else(|e| format!("✗ não enviei: {e:#}"));
                historico("voce", &frase, &m);
                return Ok(bloquear(&m));
            }
            Resposta::Nao => {
                crate::envio::descartar();
                let m = format!("cancelado; o rascunho para {} continua no campo, sem enviar", p.para);
                historico("voce", &frase, &m);
                return Ok(bloquear(&m));
            }
            Resposta::Cortada => {
                let m = format!("A frase veio cortada. Envio para {}?", p.para);
                historico("voce", &frase, &m);
                crate::sessao::abrir_para_resposta();
                return Ok(bloquear(&m));
            }
            Resposta::Outra => {
                crate::envio::descartar();
                historico("otto", "(prévia)", &format!("a prévia para {} caducou porque o usuário disse outra coisa; se ainda for enviar, rode `op previa` de novo e pergunte", p.para));
            }
        }
    }

    // Resposta a uma confirmação pendente.
    let pendente: Option<Pendente> =
        std::fs::read_to_string(caminho_pendente()).ok().and_then(|t| serde_json::from_str(&t).ok());
    if let Some(p) = pendente {
        let _ = std::fs::remove_file(caminho_pendente());
        let valido = agora_ms().saturating_sub(p.quando_ms) <= PRAZO_CONFIRMACAO_MS;
        match (valido, sim_ou_nao(&frase)) {
            (true, Some(true)) => {
                if p.janela != ativa_end {
                    return Ok(bloquear("✗ a janela mudou depois da pergunta; nada foi feito. Repita o pedido."));
                }
                let r = voz::voz(&p.frase, true, false)?;
                return Ok(bloquear(&resumo(&r)));
            }
            (true, Some(false)) => return Ok(bloquear("cancelado")),
            (false, Some(_)) => return Ok(bloquear("a confirmação expirou; repita o pedido")),
            // Outra frase: a pendência já foi descartada; segue o fluxo normal.
            _ => {}
        }
    }

    // Para a gramática: sem a palavra de arranque ("Maravilha, …") e com o nome que o ditado corta.
    let original = frase.clone();
    let ordem = !nao_e_ordem_simples(&original);
    let frase = enxugar(&frase);
    let frase = if voz::voz(&frase, false, true).is_ok_and(|r| r["tipo"] == "modelo") {
        // Segunda tentativa, sem as cortesias. Só vale se virar comando conhecido.
        let simples = enxugar(&simplificar(&original));
        let curto = simples.split_whitespace().count() <= 6;
        if curto && simples != frase && voz::voz(&simples, false, true).is_ok_and(|r| matches!(r["tipo"].as_str(), Some("direto" | "confirmar"))) {
            simples
        } else {
            original
        }
    } else {
        frase
    };
    // "Usa o Sonnet", "muda pro Codex": troca de modelo ou de motor, sem modelo.
    if ordem && let Some((motor, modelo, esforco)) = crate::modelos::falada(&frase) {
        return Ok(bloquear(&crate::modelos::aplicar(motor, modelo, esforco).unwrap_or_else(|e| format!("✗ {e:#}"))));
    }
    // "Pausa o vídeo", "continua a música": direto no reprodutor, sem modelo.
    if ordem && let Some(tocar) = midia_falada(&frase) {
        return Ok(bloquear(&match crate::receitas::midia(tocar) {
            Ok(true) => if tocar { "✓ voltou a tocar".to_string() } else { "✓ pausei".to_string() },
            Ok(false) => "Não achei nada tocando.".to_string(),
            Err(e) => format!("✗ {e:#}"),
        }));
    }
    // "Pesquisa X no YouTube": vai direto, sem modelo.
    if ordem && let Some((site, termo)) = pesquisa_falada(&frase) {
        return Ok(match crate::receitas::pesquisar(&[site.clone(), termo.clone()]) {
            Ok(v) => bloquear(&format!("✓ pesquisei \"{termo}\" no {}", v["site"].as_str().unwrap_or(&site))),
            Err(e) => bloquear(&format!("✗ {e:#}")),
        });
    }
    // primeiro só entende, sem executar; o que não é ordem simples nem chega à gramática
    let r = if ordem { voz::voz(&frase, false, true)? } else { json!({ "tipo": "modelo", "texto": frase }) };
    match r["tipo"].as_str().unwrap_or("") {
        "parar" => {
            // "Para": interrompe o que o Otto estiver fazendo (Esc no terminal dele).
            crate::motor::interromper();
            if let Ok(j) = crate::escuta::janela_operador() {
                let _ = crate::escuta::mandar_tecla("", "Escape", &j);
            }
            Ok(bloquear("✓ parei"))
        }
        "confirmar" => {
            let p = Pendente { frase: frase.clone(), janela: ativa_end, quando_ms: agora_ms() };
            std::fs::write(caminho_pendente(), serde_json::to_string(&p)?)?;
            Ok(bloquear(r["pergunta"].as_str().unwrap_or("Confirma?")))
        }
        "direto" => {
            // A janela em foco tem de ser a mesma de quando a tecla de voz foi apertada.
            if let Some(inv) = ler_invocacao() {
                let fresca = agora_ms().saturating_sub(inv.quando_ms) <= PRAZO_ALVO_MS;
                if fresca && inv.janela.is_some() && inv.janela != ativa_end {
                    return Ok(bloquear("✗ a janela em foco mudou enquanto você falava; nada foi feito. Repita o pedido."));
                }
            }
            if pasta_estado().join("pausa").exists() {
                return Ok(bloquear("⏸ está pausado. Diga \"retoma\" para continuar."));
            }
            // "Digita a previsão no meu Notas, sem enviar" é um pedido, não um ditado: vai ao modelo.
            if let Some(texto) = r["comandos"].as_array().filter(|c| c.len() == 1).and_then(|c| c[0].as_str()).and_then(|c| c.strip_prefix("wtype -- "))
                && ditado_e_pedido(texto)
            {
                historico("voce", &frase, "(foi para o modelo)");
                return Ok(seguir(&contexto(&ativa, codex)));
            }
            // Site: aba que já existe, ou aba nova. Nunca por cima da aba atual.
            if let Some(url) = r["site"].as_str() {
                let t = std::time::Instant::now();
                match crate::contexto_abas::abrir_site(url) {
                    Ok(v) => {
                        let m = match v["aba"].as_str() {
                            Some(a) => format!("✓ aba {a} ({} ms)", t.elapsed().as_millis()),
                            None => format!("✓ {url} em aba nova ({} ms)", t.elapsed().as_millis()),
                        };
                        historico("voce", &frase, &m);
                        return Ok(bloquear(&m));
                    }
                    Err(e) if e.to_string().starts_with("há ") => {
                        let m = format!("{e}. Qual?");
                        historico("voce", &frase, &m);
                        return Ok(bloquear(&m));
                    }
                    // Sem navegador aberto ou sem acessibilidade: segue o caminho antigo.
                    Err(_) => {}
                }
            }
            if let Some(m) = ja_aberto(&r["app"], &ativa) {
                historico("voce", &frase, &m);
                return Ok(bloquear(&m));
            }
            let feito = voz::voz(&frase, false, false)?;
            let m = resumo(&feito);
            historico("voce", &frase, &m);
            Ok(bloquear(&m))
        }
        // Pedido complexo ou resposta solta: segue para o modelo, com o alvo anexado.
        _ => {
            let alvo = contexto(&ativa, codex);
            historico("voce", &frase, "(foi para o modelo)");
            Ok(seguir(&alvo))
        }
    }
}

/// "Abre X": antes de abrir, procura o que já existe. Com o navegador em foco, uma aba
/// com esse nome vem primeiro; "abre o navegador" foca o que já está aberto.
fn ja_aberto(app: &Value, ativa: &Option<hypr::Janela>) -> Option<String> {
    let nome = app["nome"].as_str()?;
    if app["nova_janela"] == true {
        return None;
    }
    let t = std::time::Instant::now();
    let janelas = hypr::janelas().ok()?;
    let foco_no_navegador = ativa.as_ref().is_some_and(|j| crate::contexto_abas::e_navegador(&j.class));
    let classes: Vec<String> =
        app["classes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_lowercase)).collect()).unwrap_or_default();
    let quer_navegador = classes.iter().any(|c| crate::contexto_abas::e_navegador(c));
    if quer_navegador {
        // Já está nele, ou existe um aberto: foca em vez de abrir outra janela.
        let j = crate::contexto_abas::navegador(None).ok()?;
        hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address)))).ok()?;
        return Some(format!("✓ navegador já aberto, em foco ({} ms)", t.elapsed().as_millis()));
    }
    // "O editor", "o terminal": nome genérico não traz classe. Com uma janela dessas já aberta,
    // "abre o editor" volta para a mais recente em vez de abrir outra vazia.
    if app["generico"] == true {
        let do_papel: &[&str] = match crate::apps::normalizar(nome).to_lowercase().as_str() {
            "editor" => &["dev.zed.zed", "zed", "code", "codium", "plain"],
            _ => &[],
        };
        let mut abertas: Vec<&hypr::Janela> = janelas.iter().filter(|j| do_papel.contains(&j.class.to_lowercase().as_str())).collect();
        abertas.sort_by_key(|j| j.foco);
        if let Some(j) = abertas.first() {
            hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address)))).ok()?;
            return Some(format!("✓ {} já aberto, em foco ({} ms)", nome.to_lowercase(), t.elapsed().as_millis()));
        }
    }
    let tem_janela = janelas.iter().any(|j| classes.iter().any(|c| j.class.to_lowercase() == *c));
    // Fora do navegador, uma janela do próprio app vale mais que uma aba.
    if tem_janela && !foco_no_navegador {
        return None;
    }
    if !janelas.iter().any(|j| crate::contexto_abas::e_navegador(&j.class)) {
        return None;
    }
    match crate::contexto_abas::selecionar(None, nome) {
        Ok(v) => Some(format!("✓ aba {} ({} ms)", v["aba"].as_str().unwrap_or(nome), t.elapsed().as_millis())),
        Err(e) if e.to_string().starts_with("há ") => Some(format!("{e}. Qual?")),
        Err(_) => None,
    }
}

/// Uma linha no histórico recente (pedidos, resultados e respostas do modelo).
pub fn historico(quem: &str, frase: &str, resultado: &str) {
    use std::io::Write;
    let corte = |s: &str| s.chars().take(200).collect::<String>();
    let mut linha = json!({ "quando_ms": agora_ms() as u64, "quem": quem, "frase": corte(frase), "resultado": corte(resultado) });
    // O texto inteiro fica à parte, só para as conversas passadas no celular; o contexto do
    // modelo continua lendo os campos curtos.
    let inteiro = |s: &str| s.chars().take(8000).collect::<String>();
    if frase.chars().count() > 200 {
        linha["frase_inteira"] = json!(inteiro(frase));
    }
    if resultado.chars().count() > 200 && frase != "(comando)" {
        linha["resultado_inteiro"] = json!(inteiro(resultado));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(pasta_estado().join("historico.jsonl")) {
        let _ = writeln!(f, "{linha}");
    }
}

/// O que o modelo recebe junto de cada pedido: janela em foco, o que está aberto,
/// abas do navegador e os últimos acontecimentos (10 minutos).
fn contexto(ativa: &Option<hypr::Janela>, codex: bool) -> String {
    let mut c = String::new();
    match ativa {
        Some(j) => c += &format!("Janela em foco: {} {:?} (classe {}, área {}).\n", j.address, j.title, j.class, j.workspace.name),
        None => c += "Nenhuma janela em foco.\n",
    }
    c += "Rapidez: `op digitar` cola o texto inteiro de uma vez e é confiável, com acentos; não divida em partes. Faça tudo num lote só e confira a tela uma única vez, no fim, e só quando for preciso. Para LER uma página ou um terminal use `op texto` (texto inteiro, sem captura); para levar um trecho a outro lugar, `op texto --copiar \"começo ... fim\"` e depois, no destino, `op colar` (acha a caixa de mensagem, cola e confere sozinho, sem captura).\n";
    if let Ok(js) = hypr::janelas() {
        c += "Janelas abertas:\n";
        for j in js.iter().filter(|j| j.mapped && j.class != "operador").take(20) {
            c += &format!("- {} {} {:?} (área {})\n", j.address, j.class, j.title.chars().take(60).collect::<String>(), j.workspace.name);
        }
    }
    if let Ok((j, abas)) = crate::contexto_abas::listar(None) {
        c += &format!("Abas do navegador {} (use `op aba NOME`):\n", j.address);
        for (i, (nome, sel)) in abas.iter().take(30).enumerate() {
            c += &format!("- {}{} {}\n", i + 1, if *sel { " (ativa)" } else { "" }, nome.chars().take(70).collect::<String>());
        }
    }
    c += &crate::tentaculo::para_contexto();
    c += &crate::mesa::para_contexto();
    if let Ok(t) = std::fs::read_to_string(pasta_estado().join("historico.jsonl")) {
        let agora = agora_ms() as u64;
        let recentes: Vec<Value> = t
            .lines()
            .rev()
            .take(8)
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| agora.saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) < 600_000)
            .collect();
        if !recentes.is_empty() {
            c += "Acontecimentos recentes (do mais antigo ao mais novo):\n";
            for v in recentes.iter().rev() {
                c += &format!("- {}: {} → {}\n", v["quem"].as_str().unwrap_or(""), v["frase"].as_str().unwrap_or(""), v["resultado"].as_str().unwrap_or(""));
            }
        }
    }
    // A captura deste instante fica pronta em segundo plano: se o modelo precisar olhar a
    // tela, abre a imagem direto, sem gastar um passo com `op ver`.
    if codex {
        c = format!("Para ver a captura inicial use op ver --atual. Depois de agir use op ver.\n{c}");
    } else if !pasta_estado().join("pausa").exists() {
        if let Ok(eu) = std::env::current_exe() {
            let _ = std::process::Command::new("setsid")
                .arg("-f")
                .arg(eu)
                .arg("ver")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            c = format!(
                "Captura: a tela deste instante já está em {}. Se precisar olhar, abra com Read direto, sem `op ver` antes; depois de agir, a captura envelhece e aí sim rode `op ver`.\n{c}",
                pasta_estado().join("tela.jpg").display()
            );
        }
    }
    c.chars().take(6000).collect()
}

fn nome_trocado(frase: &str) -> bool {
    let f = crate::apps::normalizar(frase);
    f.split(|c: char| !c.is_alphanumeric()).any(|p| matches!(p, "oauth" | "oto" | "otho" | "outo"))
}

#[cfg(test)]
mod testes_ditado {
    #[test]
    fn troca_de_secao() {
        assert_eq!(super::pede_secao("Vai na seção do lado.").as_deref(), Some("proxima"));
        assert_eq!(super::pede_secao("Do outro lado da seção.").as_deref(), Some("anterior"));
        assert_eq!(super::pede_secao("Ó, tu clica nessa seção aí do Bitola.").as_deref(), Some("bitola"));
        assert_eq!(super::pede_secao("Abre o Brave."), None);
        assert_eq!(super::pede_secao("Pede para ele criar uma seção nova."), None);
    }

    #[test]
    fn parar_a_mesa() {
        for f in ["Para.", "Pare, por favor.", "Não, eu quero que você pare essa, por favor, que está em andamento agora, o desenho da mesa.", "Pode parar isso aí.", "Otto, para o desenho.", "Cancela isso."] {
            assert!(super::pede_parar_mesa(f), "{f}");
        }
        for f in ["Manda para ele.", "Abre o Zed para mim.", "Para o Bitola, diz que sim.", "Volta para o navegador."] {
            assert!(!super::pede_parar_mesa(f), "{f}");
        }
    }

    use super::{chamou, ditado_e_pedido, pede_mudo, pede_retomar};

    #[test]
    fn enxuga_o_arranque_e_o_nome() {
        assert_eq!(super::enxugar("Maravilha, volta no Z agora, por favor."), "volta no Zed agora, por favor.");
        assert_eq!(super::enxugar("Tranquilo, volta ali no Z para mim."), "volta ali no Zed para mim.");
        assert_eq!(super::enxugar("área dois"), "área dois");
        assert_eq!(super::enxugar("Ei, abre pra mim meu WhatsApp, por favor."), "abre meu WhatsApp, por favor.");
        assert_eq!(super::enxugar("Agora abro uma aba"), "abro uma aba");
    }

    #[test]
    fn desligar_mudo_e_retomar_como_o_pedro_fala() {
        use super::pede_desligar_com as desl;
        assert!(desl("E pode desligar você.", false) && !desl("Pode desligar.", true) && desl("Pode desligar, Otto.", true));
        assert!(desl("Pode parar.", true) && desl("Até mais, Otto.", true) && desl("Encerrar sessão.", true));
        assert!(desl("Eu já encontrei aqui, pode parar.", false));
        assert!(!desl("Desliga a luz da sala.", false) && !desl("Para de ouvir.", false));
        assert!(pede_mudo("Para de ouvir.") && pede_mudo("Otto, pode parar de me ouvir, por favor.") && pede_mudo("Pare de ouvir agora, por favor."));
        assert!(pede_mudo("1 minuto, Otto.") && pede_mudo("1 minuto.") && super::pede_desligar_com("Pode desligar o áudio.", true));
        assert!(pede_mudo("Espera um pouco, Otto.") && pede_mudo("Pausa, Otto, por favor.") && pede_mudo("Muta, por favor."));
        assert!(!pede_mudo("Para de ouvir essa música e abre o navegador.") && !pede_mudo("Para de tocar a música."));
        assert!(pede_mudo("Fica no mudo."));
        assert!(super::so_murmurio("Hum.") && super::so_murmurio("Ahem, hmm.") && !super::so_murmurio("Um minuto.") && !super::so_murmurio("Sim.") && !super::so_murmurio("Desce."));
        for f in [
            "Não para de ouvir.", "Não pausa o vídeo.", "Para mim.", "Para mim, ficou bom.", "Tá flutuando?", "Como deixa em tela cheia?",
            "Pesquisa teclado no Google e me diz o mais barato.", "Pesquisa no Google, quer dizer, no YouTube, violão.", "Pode desligar, não, esquece.",
            "Pode parar, mas termina esse parágrafo primeiro.", "Não vai na seção do lado.",
        ] {
            assert!(super::nao_e_ordem_simples(f), "{f}");
        }
        for f in ["Pausa o vídeo, por favor.", "Pode abrir o Brave?", "Vai na seção do lado.", "Para de ouvir.", "Digita: não vou conseguir hoje.", "Pesquisa pão e queijo no Google."] {
            assert!(!super::nao_e_ordem_simples(f), "{f}");
        }
        for f in ["Espera, abre uma aba.", "Para, Bitola.", "Tchau, isso é o que eu quero no final do texto."] {
            assert!(!super::pede_mudo(f) && !super::pede_desligar_com(f, false), "{f}");
        }
        assert!(super::pede_mudo("Muta, por favor. Para de ouvir agora, por favor."));
        assert!(super::pede_desligar_com("Tchau. Tchau, Otto.", false) && super::pede_desligar_com("Maravilha. Até mais, outro.", false));
        for f in ["Se der, fica no mudo.", "Quando terminar, desliga a escuta.", "Nem pensa nisso, desliga o microfone.", "Ele disse, desliga a escuta.", "Como eu vou pra próxima seção", "Lê a seção anterior em voz alta."] {
            assert!(super::nao_e_ordem_simples(f), "{f}");
        }
        for f in ["Por favor, fecha a aba atual?", "Opa, dá pra minimizar essa janela?", "Pra mim, maximiza a janela do terminal.", "Abaixa ainda mais o volume.", "Pesquisa Depois do Universo no YouTube."] {
            assert!(!super::nao_e_ordem_simples(f), "{f}");
        }
        assert!(!super::pede_mudo("No Zoom, muta.") && super::pede_mudo("Otto, fica no mudo rapidinho."));
        for f in ["Imprime a seção do relatório.", "A Lu comentou sobre a próxima seção.", "Resume a próxima seção, capítulo dois.", "Qual o horário da sessão de cinema"] {
            assert_eq!(super::pede_secao(f), None, "{f}");
        }
        assert_eq!(super::pede_secao("Ó, tu clica nessa seção aí do Bitola.").as_deref(), Some("bitola"));
        assert!(!super::pede_desligar_com("Na chamada, desliga o microfone.", false) && super::pede_desligar_com("Otto, desliga o microfone, por favor.", false));
        assert!(super::pede_desligar_com("Eu já encontrei aqui, pode parar.", false));
        assert_eq!(super::pede_secao("Vai pra próxima seção do PDF."), None);
        assert_eq!(super::pede_secao("Muda pra seção da direita.").as_deref(), Some("proxima"));
        assert_eq!(super::pede_secao("Vai na seção do lado.").as_deref(), Some("proxima"));
        for f in ["Por favor.", "Enfim.", "É, né.", "Valeu, cara.", "Hum."] {
            assert!(super::so_murmurio(f), "{f}");
        }
        for f in ["Ok.", "Por favor, abre o Brave.", "Sim, por favor.", "Então tá, fecha.", "E o tipo?"] {
            assert!(!super::so_murmurio(f), "{f}");
        }
        assert_eq!(super::pesquisa_falada("Pesquisa Google Maps no YouTube."), Some(("youtube".into(), "Google Maps".into())));
        assert_eq!(super::pesquisa_falada("Busca Gmail na Wikipédia."), Some(("wikipedia".into(), "Gmail".into())));
        assert_eq!(super::pesquisa_falada("Pesquisa atalhos no Google para a próxima seção."), None);
        assert_eq!(super::pesquisa_falada("No YouTube para mim, pesquisa aula de análise real."), Some(("youtube".into(), "aula de análise real".into())));
        assert_eq!(super::pesquisa_falada("Pesquisa no Google por previsão do tempo amanhã, por favor.").map(|x| x.0), Some("google".into()));
        assert_eq!(super::midia_falada("Pausa o vídeo."), Some(false));
        assert_eq!(super::midia_falada("Continua a música, por favor."), Some(true));
        assert_eq!(super::midia_falada("Pausa."), None);
        assert_eq!(super::midia_falada("Para de ouvir."), None);
        assert_eq!(super::pesquisa_falada("No YouTube para mim, pesquisa aula de análise real."), Some(("youtube".into(), "aula de análise real".into())));
        assert_eq!(super::pesquisa_falada("Pesquisa no Google por previsão do tempo amanhã, por favor."), Some(("google".into(), "previsão do tempo amanhã".into())));
        assert_eq!(super::pesquisa_falada("Abre uma aba nova e pesquisa a previsão do tempo para amanhã."), None);
        assert_eq!(super::pesquisa_falada("Procura no meu Drive o arquivo da avaliação."), None);
        assert_eq!(super::enxugar("Volta pro grep."), "Volta pro Brave.");
        assert_eq!(super::enxugar("volta para o brief."), "volta para o Brave.");
        assert_eq!(super::enxugar("Faz um grep nesse arquivo."), "Faz um grep nesse arquivo.");
        assert_eq!(pede_retomar("Retomo."), Some(String::new()));
        assert!(super::pede_desligar_com("Beleza, pode desligar, por favor.", false));
        assert!(!pede_mudo("Pausa o vídeo."));
        // Os dois casos de 21/12/2026 que não retomaram.
        assert_eq!(pede_retomar("Você consegue encerrar? Não, retoma."), Some(String::new()));
        assert_eq!(pede_retomar("Retoma. Abre o navegador e vai no WhatsApp").as_deref(), Some("Abre o navegador e vai no WhatsApp"));
        assert_eq!(pede_retomar("Pode retomar, por favor.").map(|r| super::nucleo(&r)), Some(String::new()));
        assert_eq!(pede_retomar("Retoma e abre o navegador").as_deref(), Some("abre navegador"));
        assert_eq!(pede_retomar("Está me ouvindo?"), None);
        assert_eq!(pede_retomar("Retoma a aula de onde parou"), Some("aula de onde parou".into()));
        assert!(chamou("Alto, abre o navegador") && chamou("Ô Otto") && !chamou("abre o navegador"));
    }

    #[test]
    fn cortesia_nao_muda_o_pedido() {
        let s = |f: &str| super::enxugar(&super::simplificar(f));
        assert_eq!(s("Volta ali no Zed para mim."), "Volta no Zed");
        assert_eq!(s("Abre para mim, por favor, o navegador."), "Abre o navegador");
        assert_eq!(s("Ei, abre pra mim meu WhatsApp, por favor."), "abre meu WhatsApp");
        assert_eq!(s("Tranquilo, volta ali no Z para mim."), "volta no Zed");
        assert_eq!(s("Ó, tu abre o break pra mim de novo."), "abre o Brave");
        assert_eq!(s("Agora, abre para mim o YouTube ali."), "abre o YouTube");
    }

    #[test]
    fn separa_pedido_de_ditado() {
        assert!(ditado_e_pedido("a previsão no meu notas do WhatsApp sem enviar"));
        assert!(ditado_e_pedido("isso lá na conversa"));
        assert!(ditado_e_pedido("uma resposta para o Victor"));
        assert!(!ditado_e_pedido("bom dia pessoal"));
        assert!(!ditado_e_pedido("previsão do tempo Campinas"));
    }
}
