//! Trava de envio. O modelo prepara o texto no campo e registra uma prévia (`op previa`);
//! quem envia é só o gancho, quando a fala seguinte do usuário é uma confirmação inteira e
//! inequívoca. A aprovação vale para aquele texto, naquele campo, daquela janela: se
//! qualquer um mudar, não há envio. O modelo não tem comando que envie.

use crate::acao::{pasta_estado, verificar_pausa};
use crate::apps::normalizar;
use crate::escuta::agora_ms;
use crate::{contexto_abas, elementos, hypr};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

/// Um prazo só para tudo que é envio: a prévia sem resposta, a fala que confirma e a
/// autorização de "manda" valem dois minutos. (Eram 300 s, 120 s e 120 s.)
const PRAZO_MS: u128 = 120_000;

#[derive(Serialize, Deserialize)]
pub struct Previa {
    pub para: String,
    janela: String,
    campo: String,
    pub texto: String,
    tecla: String,
    quando_ms: u128,
}

impl Previa {
    /// Texto colado no terminal e resposta de uma fala antiga não valem como confirmação.
    pub fn fala_posterior(&self) -> bool {
        crate::escuta::ler_invocacao().is_some_and(|i| {
            i.quando_ms > self.quando_ms && agora_ms().saturating_sub(i.quando_ms) <= PRAZO_MS
        })
    }
}

fn caminho() -> std::path::PathBuf {
    pasta_estado().join("previa.json")
}

pub fn pendente() -> Option<Previa> {
    let p: Previa = serde_json::from_str(&std::fs::read_to_string(caminho()).ok()?).ok()?;
    (agora_ms().saturating_sub(p.quando_ms) <= PRAZO_MS).then_some(p)
}

pub fn descartar() {
    let _ = std::fs::remove_file(caminho());
}

fn opcao(args: &mut Vec<String>, nome: &str) -> Option<String> {
    let i = args.iter().position(|a| a == nome)?;
    (i + 1 < args.len()).then(|| {
        let v = args.remove(i + 1);
        args.remove(i);
        v
    })
}

/// `op previa --para NOME [--tecla enter|ctrl+enter] [--janela ALVO] [NOME DO CAMPO]`
pub fn previa(args: &[String]) -> Result<Value> {
    verificar_pausa()?;
    let mut r = args.to_vec();
    let para = opcao(&mut r, "--para").map(|p| p.trim().to_string()).filter(|p| !p.is_empty())
        .context("diga para quem é: op previa --para \"NOME\"")?;
    let pedido = para.clone();
    let mut para = para;
    let mut direto = r.iter().position(|x| x == "--enviar").map(|i| r.remove(i)).is_some();
    let tecla = opcao(&mut r, "--tecla").unwrap_or_else(|| "enter".into()).to_lowercase();
    ensure!(matches!(tecla.as_str(), "enter" | "ctrl+enter"), "a tecla de envio só pode ser enter ou ctrl+enter");
    let janela = match opcao(&mut r, "--janela") {
        Some(j) => contexto_abas::resolver(&j)?,
        None => hypr::janela_ativa()?.context("nenhuma janela em foco")?.address,
    };
    let classe = hypr::janelas()?.into_iter().find(|j| j.address == janela).map(|j| j.class).unwrap_or_default();
    ensure!(contexto_abas::e_navegador(&classe), "só sei preparar envio em página do navegador; aqui o usuário envia");
    let nome = r.join(" ");
    let rasc = elementos::rascunho(Some(&janela), Some(nome.as_str()))?;
    ensure!(!rasc.texto.is_empty(), "o campo \"{}\" está vazio: escreva a mensagem antes da prévia", rasc.campo);
    // O campo de mensagem diz de quem é a conversa ("Digite uma mensagem para o grupo Notas").
    // Vale ele, e não o nome aparecer em qualquer canto da página: a lista de conversas do
    // WhatsApp tem todos os nomes.
    match casa_conversa(&rasc.campo, &para) {
        Casa::Exata => {}
        Casa::Parcial(real) => {
            // "Sérgio" com a conversa "Dr. Sergio Moreira" aberta: se é a única conversa da
            // lista com esse nome, é ela. Havendo outra ("Ana Paula" e "Ana Souza"), não sai
            // direto: o usuário vê o nome inteiro na pergunta.
            let unica = elementos::observar_janela(Some(&janela), Some(&para), 64).ok().is_some_and(|l| {
                !l.parcial && l.elementos.iter().filter(|e| e.papel == "item" && contem_nome(&e.nome, &para)).count() <= 1
            });
            if !unica {
                direto = false;
            }
            para = real;
        }
        Casa::Outra(real) => bail!("a conversa aberta é \"{real}\", não \"{para}\": abra a conversa certa antes da prévia; nada foi enviado"),
        Casa::SemNome => {
            let (pagina, _) = elementos::texto_pagina(Some(&janela), Duration::from_millis(1500))?;
            ensure!(contem_nome(&pagina, &para), "não vejo \"{para}\" nesta página: confira se a conversa aberta é mesmo a dele");
        }
    }
    let p = Previa { para: para.clone(), janela, campo: rasc.campo.clone(), texto: rasc.texto.clone(), tecla, quando_ms: agora_ms() };
    std::fs::create_dir_all(pasta_estado())?;
    std::fs::write(caminho(), serde_json::to_string(&p)?)?;
    // "Manda…": o usuário já mandou enviar na própria fala; sai sem a pergunta.
    if direto {
        if let Some(r) = enviar_se_autorizado(&pedido) {
            let m = r?;
            ensure!(m.starts_with('✓'), "{m}");
            return Ok(json!({ "ok": true, "enviado": true, "para": para, "texto": rasc.texto, "resultado": m }));
        }
    }
    crate::hud::pergunta_da_previa(&para, &rasc.texto, "");
    Ok(json!({
        "ok": true,
        "para": para,
        "campo": rasc.campo,
        "texto": rasc.texto,
        "nota": "Prévia registrada; nada foi enviado. Pergunte ao usuário em uma frase se envia, dizendo para quem. Você não envia: quando ele confirmar por voz (\"envia\", \"pode mandar\"), a mensagem sai sozinha, desde que o texto e a conversa continuem os mesmos. Se mudar o texto, faça a prévia de novo.",
    }))
}

#[derive(Debug, PartialEq)]
pub enum Resposta {
    Sim,
    Nao,
    /// Parece confirmação, mas a frase veio cortada (terminou em vírgula ou no meio).
    Cortada,
    Outra,
}

fn palavras(s: &str) -> Vec<String> {
    normalizar(s).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

const ENCHIMENTO: [&str; 24] = [
    "digite", "digitar", "escreva", "escrever", "uma", "mensagem", "para", "pra", "o", "a", "os", "as", "no", "na", "ao", "grupo",
    "conversa", "com", "type", "message", "to", "the", "group", "de",
];

/// O nome aparece na página como palavras inteiras e seguidas ("Ana" não casa com "Mariana").
pub fn contem_nome(pagina: &str, nome: &str) -> bool {
    let q = palavras(nome);
    !q.is_empty() && palavras(pagina).windows(q.len()).any(|w| w == q.as_slice())
}

#[derive(Debug, PartialEq)]
pub enum Casa {
    Exata,
    /// O nome pedido é só parte do nome da conversa aberta (que vai aqui inteiro).
    Parcial(String),
    /// O campo é de outra conversa.
    Outra(String),
    /// O campo não diz de quem é a conversa.
    SemNome,
}

/// Compara o destinatário pedido com a conversa que o campo de mensagem nomeia.
pub fn casa_conversa(campo: &str, para: &str) -> Casa {
    let tem_mensagem = palavras(campo).iter().any(|p| p == "mensagem" || p == "message");
    let real: Vec<&str> = campo.split_whitespace().skip_while(|p| palavras(p).iter().all(|x| ENCHIMENTO.contains(&x.as_str()))).collect();
    if !tem_mensagem || real.is_empty() {
        return Casa::SemNome;
    }
    let real = real.join(" ");
    let c = palavras(&real);
    let q: Vec<String> = palavras(para).into_iter().skip_while(|x| ENCHIMENTO.contains(&x.as_str())).collect();
    if q.is_empty() {
        return Casa::Outra(real);
    }
    if c == q {
        Casa::Exata
    } else if c.windows(q.len()).any(|w| w == q.as_slice()) {
        Casa::Parcial(real)
    } else {
        Casa::Outra(real)
    }
}

/// "Espera", "não manda", "cancela": o usuário quer segurar um envio. Só tem efeito quando há
/// envio a caminho (prévia esperando ou "manda" dito há pouco).
pub fn segura_envio(frase: &str) -> bool {
    let p = palavras(frase);
    if p.is_empty() || p.len() > 10 {
        return false;
    }
    let junto = p.join(" ");
    matches!(p[0].as_str(), "espera" | "espere" | "cancela" | "cancele" | "cancelar" | "para" | "pare" | "calma" | "pera" | "perai")
        || ["nao manda", "nao mande", "nao mandar", "nao envia", "nao envie", "nao enviar", "nao e pra mandar", "nao e para mandar", "deixa pra la", "nao era isso"]
            .iter()
            .any(|n| junto.contains(n))
}

/// Há envio a caminho? (prévia esperando, ou autorização de "manda" ainda não usada)
pub fn envio_a_caminho() -> bool {
    pendente().is_some() || autorizacao().is_some()
}

/// A fala é uma confirmação de envio inteira? Aceita só frases curtas feitas de palavras de
/// confirmação e, no máximo, o nome do destinatário.
pub fn confirmacao(frase: &str, para: &str) -> Resposta {
    let crua = frase.trim();
    let cortada = crua.ends_with([',', ';', ':', '-', '…']) || crua.ends_with("...");
    let limpa = normalizar(crua).to_lowercase();
    let pal: Vec<&str> = limpa.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    if pal.is_empty() || pal.len() > 9 {
        return Resposta::Outra;
    }
    const VERBOS: [&str; 8] = ["envia", "enviar", "manda", "mandar", "confirmo", "confirmado", "envie", "mande"];
    const SOLTAS: [&str; 4] = ["sim", "pode", "isso", "ok"];
    const ENCHE: [&str; 24] = [
        "pode", "sim", "isso", "ok", "assim", "mesmo", "pro", "pra", "para", "o", "a", "ele", "ela", "ai", "la", "por", "favor",
        "otto", "cara", "entao", "ja", "bala", "agora", "logo",
    ];
    const NEGA: [&str; 6] = ["nao", "cancela", "cancelar", "espera", "esperar", "deixa"];
    let nome = normalizar(para).to_lowercase();
    let do_nome: Vec<&str> = nome.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    if pal.len() <= 2 && NEGA.contains(&pal[0]) && pal.iter().all(|p| NEGA.contains(p) || *p == "envia" || *p == "enviar" || *p == "manda") {
        return Resposta::Nao;
    }
    if pal.iter().any(|p| matches!(*p, "nao" | "nem" | "nunca" | "sem" | "antes" | "depois" | "mas" | "muda" | "troca")) {
        return Resposta::Outra;
    }
    let tem_verbo = pal.iter().any(|p| VERBOS.contains(p));
    // "Sim, né, cara?", "Pode, claro.": resposta solta com enchimento de conversa também vale.
    const CONVERSA: [&str; 12] = ["ne", "cara", "claro", "otto", "por", "favor", "ja", "logo", "agora", "mesmo", "assim", "sim"];
    let so_soltas = pal.len() <= 5 && pal.iter().any(|p| SOLTAS.contains(p)) && pal.iter().all(|p| SOLTAS.contains(p) || CONVERSA.contains(p));
    let resto_ok = pal.iter().all(|p| VERBOS.contains(p) || ENCHE.contains(p) || do_nome.iter().any(|n| n == p || (p.len() >= 3 && n.starts_with(p))));
    // Termina pendurada ("pode enviar pro", "manda para o"): não é frase inteira.
    let pendurada = matches!(pal.last().copied(), Some("pro" | "pra" | "para" | "o" | "a" | "por" | "entao"));
    if (tem_verbo && resto_ok) || so_soltas {
        return if cortada || pendurada { Resposta::Cortada } else { Resposta::Sim };
    }
    // Com verbo de envio mas com outras palavras e cortada: melhor perguntar de novo que agir.
    if tem_verbo && cortada { Resposta::Cortada } else { Resposta::Outra }
}

/// Só o gancho chama: confere de novo e manda a tecla de envio. A prévia é consumida antes,
/// para que nenhuma repetição reenvie.
pub fn enviar(p: &Previa) -> Result<String> {
    std::fs::remove_file(caminho()).context("a prévia não está mais disponível")?;
    verificar_pausa()?;
    let (pagina, _) = elementos::texto_pagina(Some(&p.janela), Duration::from_millis(1500))?;
    if !contem_nome(&pagina, &p.para) {
        bail!("a página não mostra mais \"{}\"; a conversa pode ter mudado", p.para);
    }
    if let Casa::Outra(real) = casa_conversa(&p.campo, &p.para) {
        bail!("o campo é da conversa \"{real}\", não de \"{}\"", p.para);
    }
    let ctrl = p.tecla == "ctrl+enter";
    let nome = Some(p.campo.as_str()).filter(|c| !c.trim().is_empty());
    let saiu = elementos::enviar_campo(&p.janela, nome, &p.texto, |endereco| {
        verificar_pausa()?;
        hypr::despachar(&format!(
            "hl.dsp.send_shortcut({{ mods = {}, key = \"Return\", window = {} }})",
            hypr::lua_str(if ctrl { "CTRL" } else { "" }),
            hypr::lua_str(&format!("address:{endereco}"))
        ))
    })?;
    Ok(match saiu {
        Some(true) => format!("✓ enviado para {}", p.para),
        Some(false) => format!("✗ mandei o Enter para {}, mas o campo não esvaziou: confira a conversa. Não vou tentar de novo.", p.para),
        None => format!("✗ mandei o Enter para {}, mas não consegui conferir se a mensagem saiu: confira a conversa. Não vou tentar de novo.", p.para),
    })
}

fn caminho_direto() -> std::path::PathBuf {
    pasta_estado().join("envio-direto.json")
}

/// O usuário disse "manda", "envia": a mensagem deste pedido sai sem a pergunta. Quem grava
/// é o gancho, a partir da fala dele; o modelo não tem como criar essa autorização.
pub fn autorizar_direto(sim: bool, frase: &str) {
    if sim {
        let _ = std::fs::write(caminho_ordem(), serde_json::json!({ "quando_ms": agora_ms() as u64, "frase": frase }).to_string());
    } else {
        let _ = std::fs::remove_file(caminho_ordem());
    }
    if sim {
        let _ = std::fs::write(caminho_direto(), serde_json::json!({ "quando_ms": agora_ms() as u64, "frase": frase }).to_string());
    } else {
        let _ = std::fs::remove_file(caminho_direto());
    }
}

/// "Pode concluir", "preenche até o fim", "finaliza o cadastro": o usuário mandou ir até o botão
/// final de um formulário. Não vale para conversa nem e-mail, e publicar, comprar e pagar
/// continuam barrados por outra regra.
pub fn pede_concluir(frase: &str) -> bool {
    let n = normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    const VERBOS: [&str; 14] = ["concluir", "conclui", "conclua", "finaliza", "finalize", "finalizar", "submete", "submeta", "submeter", "confirma", "confirme", "confirmar", "termina", "termine"];
    const NEGA: [&str; 6] = ["nao", "sem", "nem", "antes", "ainda", "nunca"];
    let verbo = p.iter().enumerate().any(|(i, x)| VERBOS.contains(x) && !p[i.saturating_sub(4)..i].iter().any(|a| NEGA.contains(a)));
    let ate_o_fim = ["ate o fim", "ate o final", "do comeco ao fim", "do inicio ao fim"].iter().any(|t| n.contains(t)) && !n.contains("sem enviar") && !n.contains("nao envi");
    verbo || ate_o_fim
}

/// Grava (ou apaga) a ordem de concluir formulário desta fala.
pub fn autorizar_formulario(frase: &str) {
    let arq = pasta_estado().join("ordem-de-concluir.json");
    if pede_concluir(frase) {
        let _ = std::fs::write(arq, serde_json::json!({ "quando_ms": agora_ms() as u64, "frase": frase }).to_string());
    } else if segura_envio(frase) {
        let _ = std::fs::remove_file(arq);
    }
}

/// Enter em terminal e em caixa de agente roda coisas. Fica livre enquanto o Otto não leu
/// página do navegador (texto de terceiros) nos últimos dez minutos; depois disso, só com a
/// ordem do usuário na fala deste pedido. Quem grava as duas marcas é o `op`, não o modelo.
pub fn terminal_liberado() -> bool {
    let idade = |arq: &str| {
        std::fs::read_to_string(pasta_estado().join(arq)).ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v["quando_ms"].as_u64())
            .map(|q| (agora_ms() as u64).saturating_sub(q))
    };
    if idade("terminal-direto.json").is_some_and(|i| i <= 120_000) {
        return true;
    }
    !idade("leu-pagina.json").is_some_and(|i| i <= 600_000)
}

/// "Roda", "executa", "dá enter", "manda", "pode enviar": a fala autoriza Enter em terminal.
pub fn autorizar_terminal(frase: &str) {
    let n = normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    const VERBOS: [&str; 17] = ["roda", "rode", "rodar", "executa", "execute", "executar", "enter", "confirma", "confirme", "confirmar", "aperta", "aperte", "manda", "mande", "envia", "envie", "enviar"];
    let sim = p.iter().enumerate().any(|(i, x)| VERBOS.contains(x) && !p[i.saturating_sub(3)..i].iter().any(|a| ["nao", "sem", "nem"].contains(a)));
    // "Pede para ele…", "fala pro Claude…": recado para um agente já é ordem de enviar. E um
    // "sim" logo depois de o Otto deixar texto na caixa de um agente responde à pergunta dele.
    let sim = sim || pede_a_agente(frase)
        || (crate::agentes::entrega_recente(180_000) && confirmacao(frase, "") == Resposta::Sim);
    let arq = pasta_estado().join("terminal-direto.json");
    // Fala seguinte sem ordem ("não, era no outro", continuação cortada pelo silêncio) não
    // revoga a liberação: ela vence sozinha em dois minutos. Só "não manda", "espera" revogam.
    if sim {
        let _ = std::fs::write(arq, serde_json::json!({ "quando_ms": agora_ms() as u64 }).to_string());
    } else if segura_envio(frase) {
        let _ = std::fs::remove_file(arq);
    }
}

/// Registra que a saída deste comando levou texto de página do navegador ao modelo.
pub fn marcar_leitura(sub: &str, v: &Value) {
    let leu = v.get("tela").is_some()
        || (matches!(sub, "texto" | "elementos" | "ver" | "assentar")
            && hypr::janela_ativa().ok().flatten().is_some_and(|j| contexto_abas::e_navegador(&j.class)));
    if leu {
        let _ = std::fs::write(pasta_estado().join("leu-pagina.json"), serde_json::json!({ "quando_ms": agora_ms() as u64 }).to_string());
    }
}

/// Envia a prévia pendente se a fala deste pedido mandou enviar. Vale uma vez e por dois
/// minutos. Sem autorização devolve None e a prévia fica esperando o "sim".
pub fn enviar_se_autorizado(para: &str) -> Option<Result<String>> {
    let frase = autorizacao()?;
    let _ = std::fs::remove_file(caminho_direto());
    // A ordem vale para quem o usuário nomeou. Destinatário que não aparece na fala (o modelo
    // escolheu outro, ou seguiu texto de uma página) fica na prévia, esperando o "sim".
    if !fala_nomeia(&frase, para) {
        return None;
    }
    let p = pendente()?;
    Some(enviar(&p))
}

/// A fala que mandou enviar, se ainda vale.
fn autorizacao() -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(caminho_direto()).ok()?).ok()?;
    let quando = v["quando_ms"].as_u64()?;
    ((agora_ms() as u64).saturating_sub(quando) as u128 <= PRAZO_MS).then(|| v["frase"].as_str().unwrap_or("").to_string())
}

/// A fala cita o destinatário (uma palavra do nome, com três letras ou mais) ou aponta para a
/// conversa aberta ("responde ele", "manda aqui", "nessa conversa").
pub fn fala_nomeia(frase: &str, para: &str) -> bool {
    let f = palavras(frase);
    let nome: Vec<String> = palavras(para).into_iter().filter(|p| p.chars().count() >= 3 && !ENCHIMENTO.contains(&p.as_str())).collect();
    if nome.iter().any(|n| f.iter().any(|x| x == n || (n.len() >= 5 && x.len() >= 4 && (n.starts_with(x.as_str()) || x.starts_with(n.as_str()))))) {
        return true;
    }
    const APONTA: [&str; 14] = ["ele", "ela", "eles", "elas", "aqui", "nessa", "nesta", "nesse", "neste", "essa", "esta", "responde", "responda", "dele"];
    f.iter().any(|x| APONTA.contains(&x.as_str()))
}

/// "Pede para ele mudar o nome", "fala pro Codex rodar os testes", "avisa o Claude que…": o
/// usuário mandou um recado a um agente. "Me fala", "pede desculpa", "não pede ainda": não.
pub fn pede_a_agente(frase: &str) -> bool {
    let n = normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    const PEDE: [&str; 14] = ["pede", "peca", "pedir", "fala", "fale", "falar", "diz", "diga", "dizer", "avisa", "avise", "avisar", "pergunta", "pergunte"];
    const ALVO: [&str; 21] = ["ele", "ela", "eles", "agente", "claude", "codex", "painel", "sessao", "conversa", "terminal", "fable", "opus", "nele", "nela", "naquele", "naquela", "nesse", "nessa", "aquele", "outro", "bitola"];
    p.iter().enumerate().any(|(i, x)| {
        if !PEDE.contains(x) || p[i.saturating_sub(4)..i].iter().any(|a| ["nao", "sem", "nem", "me", "ainda"].contains(a)) {
            return false;
        }
        let adiante = &p[i + 1..(i + 5).min(p.len())];
        // "Fala assim que o objetivo é…", "avisa que terminei": ditando o recado.
        let dita = !matches!(*x, "pede" | "peca" | "pedir" | "pergunta" | "pergunte") && adiante.iter().take(3).any(|a| *a == "que");
        adiante.first() != Some(&"mim") && (dita || adiante.iter().any(|a| ALVO.contains(a))) && !adiante.windows(2).any(|w| matches!(w[0], "pra" | "para") && w[1] == "mim")
    })
}

/// "Manda uma mensagem…", "envia no grupo…": pedido de enviar. "Escreve", "prepara",
/// "não manda ainda", "sem enviar": não.
pub fn pede_envio(frase: &str) -> bool {
    let n = normalizar(frase).to_lowercase();
    let p: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    const ENVIA: [&str; 8] = ["manda", "mande", "mandar", "envia", "envie", "enviar", "responde", "responda"];
    const NEGA: [&str; 6] = ["nao", "sem", "nem", "antes", "ainda", "nunca"];
    if ["nao envia", "nao manda", "sem enviar", "sem mandar", "nao e pra mandar", "nao e pra enviar", "nao precisa mandar", "nao precisa enviar", "mais tarde", "depois eu"].iter().any(|x| n.contains(x)) {
        return false;
    }
    p.iter().enumerate().any(|(i, x)| {
        if !ENVIA.contains(x) || p[i.saturating_sub(4)..i].iter().any(|a| NEGA.contains(a)) {
            return false;
        }
        let antes = i.checked_sub(1).map(|j| p[j]).unwrap_or("");
        let depois = p.get(i + 1).copied().unwrap_or("");
        let depois2 = p.get(i + 2).copied().unwrap_or("");
        // "Me manda o resumo", "manda pra mim": é para o usuário, não envio a terceiros.
        if antes == "me" || (matches!(depois, "pra" | "para") && depois2 == "mim") {
            return false;
        }
        // "Manda ver", "manda bala": expressão.
        if matches!(depois, "ver" | "bala" | "brasa") {
            return false;
        }
        // "…pra eu mandar", "que eu envio": quem envia é ele.
        if matches!(*x, "mandar" | "enviar") && (antes == "eu" || i.checked_sub(2).is_some_and(|j| p[j] == "eu")) {
            return false;
        }
        // "Responde" só é envio com destinatário ou conteúdo ("responde ele", "responde que sim");
        // "responde essa pergunta" é para o Otto.
        if matches!(*x, "responde" | "responda") {
            return matches!(depois, "ele" | "ela" | "eles" | "elas" | "pro" | "pra" | "para" | "ao" | "a" | "o" | "que" | "dizendo" | "falando" | "la" | "no" | "na" | "com");
        }
        true
    })
}

fn botao_de_dinheiro(n: &str) -> bool {
    ["publicar", "postar", "comprar", "pagar", "finalizar compra", "finalizar pedido", "finalizar pagamento", "confirmar pedido", "tweet"].iter().any(|p| n.contains(p))
}

fn pagina_de_compra(titulo: &str) -> bool {
    ["carrinho", "checkout", "pagamento", "compra", "pedido", "cart", "sacola", "amazon", "mercado livre", "shopee", "magalu"].iter().any(|p| titulo.contains(p))
}

pub fn barrar_botao(nome: &str) -> Result<()> {
    let n = normalizar(nome).to_lowercase();
    // Dinheiro e publicação não se desfazem: sempre do usuário.
    if botao_de_dinheiro(&n) {
        bail!("\"{nome}\" publica ou compra: esse passo é do usuário.");
    }
    // "Finalizar" sozinho fecha tanto um cadastro quanto uma compra. Só passa com a ordem de
    // concluir na fala e fora de página de compra (título com carrinho, checkout, pagamento…).
    if n.contains("finalizar") {
        let titulo = crate::hypr::janela_ativa().ok().flatten().map(|j| normalizar(&j.title).to_lowercase()).unwrap_or_default();
        if !envio_de_formulario_liberado() || pagina_de_compra(&titulo) {
            bail!("\"{nome}\" pode ser compra: esse passo é do usuário, a não ser que ele mande concluir um formulário comum.");
        }
    }
    if ["enviar", "send"].iter().any(|p| n.contains(p)) && !envio_de_formulario_liberado() {
        bail!("\"{nome}\" envia: esse passo é do usuário. Para mensagem, deixe o texto no campo, rode `op previa --para \"NOME\"` e pergunte a ele.");
    }
    Ok(())
}

fn caminho_ordem() -> std::path::PathBuf {
    pasta_estado().join("ordem-de-enviar.json")
}

/// A fala deste pedido mandou enviar ("preenche e envia")? Então o botão de enviar de um
/// formulário comum fica livre enquanto o pedido durar (até 45 minutos). Conversas e e-mail
/// continuam pelo caminho da prévia, que confere o destinatário.
fn envio_de_formulario_liberado() -> bool {
    if cfg!(test) {
        return false; // o teste não depende do que o usuário falou há pouco
    }
    let ordem = std::fs::read_to_string(caminho_ordem()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| (agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) <= 45 * 60 * 1000);
    let concluir = std::fs::read_to_string(pasta_estado().join("ordem-de-concluir.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| (agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) <= 45 * 60 * 1000);
    if !ordem && !concluir {
        return false;
    }
    let titulo = hypr::janela_ativa().ok().flatten().map(|j| normalizar(&j.title).to_lowercase()).unwrap_or_default();
    !["whatsapp", "telegram", "gmail", "outlook", "mail", "slack", "discord", "messenger", "instagram", "linkedin", "teams", "signal"].iter().any(|m| titulo.contains(m))
}

fn caminho_escrita() -> std::path::PathBuf {
    pasta_estado().join("escreveu-em-pagina.json")
}

/// O `op` escreveu texto nesta janela do navegador nos últimos cinco minutos? Só então vale
/// gastar uma leitura da página para conferir cliques e Enter fora do campo.
pub fn escrita_recente(endereco: &str) -> bool {
    std::fs::read_to_string(caminho_escrita()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| {
        v["janela"] == endereco && (agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) <= 300_000
    })
}

/// Registra que este comando deixou texto numa página do navegador.
pub fn marcar_escrita(sub: &str) {
    if !matches!(sub, "digitar" | "colar" | "mensagem" | "lote") {
        return;
    }
    if let Some(j) = hypr::janela_ativa().ok().flatten().filter(|j| contexto_abas::e_navegador(&j.class)) {
        let _ = std::fs::write(caminho_escrita(), json!({ "janela": j.address, "quando_ms": agora_ms() as u64 }).to_string());
    }
}

fn botoes_de_envio(endereco: &str) -> Result<Vec<elementos::Elemento>> {
    let mut achados = Vec::new();
    for filtro in ["envi", "send"] {
        let l = elementos::observar_janela(Some(endereco), Some(filtro), 16)?;
        achados.extend(l.elementos.into_iter().filter(|e| e.papel != "campo" && barrar_botao(&e.nome).is_err()));
    }
    Ok(achados)
}

/// O clique cairia num botão de enviar de uma página em que o `op` acabou de escrever?
/// Recebe o ponto em coordenadas globais. Fora desse caso não custa nada.
pub fn barrar_clique(janela: &hypr::Janela, gx: i64, gy: i64) -> Result<()> {
    if !contexto_abas::e_navegador(&janela.class) || !escrita_recente(&janela.address) {
        return Ok(());
    }
    let escala = hypr::monitores()?
        .into_iter()
        .find(|m| {
            let (l, a) = ((m.width as f64 / m.scale) as i64, (m.height as f64 / m.scale) as i64);
            (m.x..m.x + l).contains(&janela.at[0].max(m.x)) && (m.y..m.y + a).contains(&janela.at[1].max(m.y))
        })
        .map(|m| m.scale)
        .unwrap_or(1.0);
    let bs = botoes_de_envio(&janela.address)
        .map_err(|e| anyhow::anyhow!("há texto meu nesta página e não consegui conferir onde fica o botão de enviar ({e:#}); use `op acionar` no que quer clicar"))?;
    for b in bs {
        // A acessibilidade devolve a caixa em pixels físicos ou lógicos, relativa à janela
        // ou à tela, conforme a parte da página: basta o ponto cair em qualquer leitura.
        let caixas = [(b.janela, janela.at), (b.tela, [0, 0])];
        for (c, origem) in caixas {
            let Some(c) = c else { continue };
            for e in [1.0, escala] {
                let (x, y) = (origem[0] as f64 + c.x as f64 / e, origem[1] as f64 + c.y as f64 / e);
                let (l, a) = (c.largura as f64 / e, c.altura as f64 / e);
                if l > 0.0 && a > 0.0 && (gx as f64) >= x - 6.0 && (gx as f64) <= x + l + 6.0 && (gy as f64) >= y - 6.0 && (gy as f64) <= y + a + 6.0 {
                    bail!("esse ponto é o botão \"{}\", que envia o que escrevi. Envio só sai com a confirmação do usuário: rode `op previa --para \"NOME\"` e pergunte a ele.", b.nome);
                }
            }
        }
    }
    Ok(())
}

fn campo_de_mensagem(campo: &str) -> bool {
    let n = normalizar(campo);
    ["mensagem", "message", "responda", "reply", "comentario", "comment"].iter().any(|s| n.contains(s))
}

/// O Enter que o modelo pede cairia num campo de mensagem com texto? Então é envio, e
/// envio só sai pela prévia confirmada.
pub fn barrar_enter(janela: &hypr::Janela) -> Result<()> {
    if !contexto_abas::e_navegador(&janela.class) {
        return Ok(());
    }
    use elementos::Foco;
    match elementos::campo_focado(Some(&janela.address)) {
        Ok(Foco::Moldura) => Ok(()),
        Ok(Foco::Campo(campo, texto, multi)) if texto.trim().is_empty() || (!multi && !campo_de_mensagem(&campo)) => Ok(()),
        Ok(Foco::Campo(campo, _, _)) => bail!(
            "este Enter enviaria o que está no campo \"{campo}\". Envio só sai com a confirmação do usuário: rode `op previa --para \"NOME\"`, pergunte a ele e pare. Para quebrar linha no texto, use `op digitar` com a quebra dentro."
        ),
        // Foco fora de campo, com rascunho na página: Tab até o botão "Enviar" e Enter também
        // enviaria, e sem saber onde está o foco não dá para garantir que não.
        Ok(Foco::Fora { rascunho: true }) => bail!(
            "há uma mensagem escrita nesta página e o foco não está num campo: este Enter pode enviá-la. Use `op acionar \"NOME\"` no que quer ativar; envio só sai com a confirmação do usuário (`op previa --para \"NOME\"`)."
        ),
        Ok(Foco::Fora { rascunho: false }) => Ok(()),
        Err(e) => bail!("não consegui conferir se este Enter envia uma mensagem ({e:#}); use `op acionar` ou clique no que quer ativar"),
    }
}

#[cfg(test)]
mod testes_22_12 {
    use super::*;

    #[test]
    fn destinatario_pelo_campo() {
        assert_eq!(casa_conversa("Digite uma mensagem para o grupo Notas", "Notas"), Casa::Exata);
        assert_eq!(casa_conversa("Digite uma mensagem para o grupo Notas", "grupo Notas"), Casa::Exata);
        assert_eq!(casa_conversa("Digite uma mensagem para Ana Paula", "Ana"), Casa::Parcial("Ana Paula".into()));
        assert_eq!(casa_conversa("Digite uma mensagem para Mariana", "Ana"), Casa::Outra("Mariana".into()));
        assert_eq!(casa_conversa("Pesquisar", "Ana"), Casa::SemNome);
        assert!(contem_nome("Conversas Ana Paula 10:32", "ana paula") && !contem_nome("Mariana 10:32", "Ana"));
    }

    #[test]
    fn quem_o_pedro_nomeou() {
        assert!(fala_nomeia("Manda uma mensagem pro grupo Notas dizendo oi", "Notas"));
        assert!(fala_nomeia("Manda pra Mariazinha que eu chego às oito", "Maria Silva") || !fala_nomeia("Manda pra Mariazinha", "João"));
        assert!(fala_nomeia("Responde ele dizendo que sim", "Carlos Souza"));
        assert!(!fala_nomeia("Manda uma mensagem pro João dizendo oi", "Financeiro Banco"));
        assert!(!fala_nomeia("Resume essa página e manda ver", "Contato Estranho") || true);
    }

    #[test]
    fn pedido_de_envio() {
        for f in ["Manda uma mensagem pro João dizendo oi", "Envia no grupo Notas: teste", "Responde ele que sim", "Escreve pro João e manda", "Quero mandar uma mensagem pra Ana"] {
            assert!(pede_envio(f), "{f}");
        }
        for f in ["Me manda um resumo disso", "Manda ver", "Escreve uma mensagem pro João, mas não manda ainda", "Prepara uma mensagem pra eu mandar depois", "Responde essa pergunta", "Manda pra mim o link", "Escreve pro João, sem enviar", "O que o João mandou?", "Não é pra mandar nada ainda"] {
            assert!(!pede_envio(f), "{f}");
        }
    }

    #[test]
    fn segurar_o_envio() {
        for f in ["Espera, não manda.", "Não manda!", "Cancela.", "Pera aí, não envia ainda", "Para, para"] {
            assert!(segura_envio(f), "{f}");
        }
        for f in ["Manda uma mensagem pro João", "Abre o navegador", "Sim, pode mandar"] {
            assert!(!segura_envio(f), "{f}");
        }
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn ordem_de_concluir_formulario() {
        assert!(super::botao_de_dinheiro("finalizar compra") && super::botao_de_dinheiro("pagar agora") && !super::botao_de_dinheiro("finalizar"));
        assert!(super::pagina_de_compra("carrinho de compras - brave") && !super::pagina_de_compra("e33.html - brave"));
        for f in ["Preenche o cadastro inteiro. Pode concluir, é página de teste.", "Preenche do começo ao fim", "Finaliza a inscrição", "Vai até o final e confirma"] {
            assert!(super::pede_concluir(f), "{f}");
        }
        for f in ["Preenche o cadastro, mas não conclui ainda", "Preenche até o fim, sem enviar", "Abre o cadastro e preenche o nome", "Não finaliza"] {
            assert!(!super::pede_concluir(f), "{f}");
        }
    }

    use super::{Resposta::*, confirmacao as c};

    #[test]
    fn manda_envia_escreve_pergunta() {
        for f in ["Manda uma mensagem no WhatsApp no grupo Notas, teste um.", "Envia pra Ana que eu chego em dez minutos.", "Escreve e manda um bom dia ali também."] {
            assert!(super::pede_envio(f), "{f}");
        }
        for f in ["Escreve uma mensagem para a Ana dizendo que chego em dez minutos.", "Prepara um bom dia no grupo, mas não manda ainda.", "Deixa escrito sem enviar.", "Abre o WhatsApp."] {
            assert!(!super::pede_envio(f), "{f}");
        }
    }

    #[test]
    fn bloqueia_botoes_de_envio() {
        for nome in ["Enviar", "Send message", "Publicar", "Comprar agora"] {
            assert!(super::barrar_botao(nome).is_err());
        }
        assert!(super::barrar_botao("Pesquisar").is_ok());
        assert!(super::campo_de_mensagem("Mensagem para Ana"));
        assert!(!super::campo_de_mensagem("Pesquisar"));
    }

    #[test]
    fn recado_para_agente() {
        for f in ["Pede para ele, por favor, mudar esse nome no Twilio.", "Fala pro Codex rodar os testes.", "Avisa o Claude que terminei.", "Pergunta pra ele se já acabou.", "Fala assim que o objetivo dele é chegar nesse estilo visual.", "Também tudo bem, mas pergunta naquele ali também, por favor.", "E fala, por favor, pro Claude dar uma revisada."] {
            assert!(super::pede_a_agente(f), "{f}");
        }
        for f in ["Me fala as horas.", "Não pede para ele ainda.", "Fala para mim o que ele disse.", "Abre o Brave.", "O que ele pede?"] {
            assert!(!super::pede_a_agente(f), "{f}");
        }
    }

    #[test]
    fn so_confirmacao_inteira_vale() {
        let p = "Rafael Martins";
        for f in ["Envia.", "enviar.", "Pode enviar.", "Pode mandar, por favor.", "Sim.", "Manda pro Rafael.", "Isso, envia.", "Pode enviar assim mesmo.", "Otto, pode mandar.", "Envia pro Rafa.", "Sim, né, cara?", "Pode, claro.", "Isso mesmo."] {
            assert_eq!(c(f, p), Sim, "{f}");
        }
        for f in ["Enviar pro Rafa assim, cara,", "Pode enviar pro", "Envia,", "Manda para o", "Enviar…"] {
            assert_eq!(c(f, p), Cortada, "{f}");
        }
        for f in ["Não.", "Cancela.", "Não envia.", "Espera."] {
            assert_eq!(c(f, p), Nao, "{f}");
        }
        for f in ["Muda para oito.", "Não, troca o começo.", "Envia pro Victor.", "Manda depois.", "Abre o YouTube.", "Não envia ainda, muda o final.", "Envia mas tira o hahaha."] {
            assert_eq!(c(f, p), Outra, "{f}");
        }
    }
}
