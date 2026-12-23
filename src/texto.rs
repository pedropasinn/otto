//! Pegar texto sem mouse: do navegador pela acessibilidade, da conversa de agente pelo
//! registro da sessão exata do painel, do terminal pelo tuios, e da área de transferência.
//!
//! A fonte é resolvida uma vez, pela janela em foco. Se o trecho pedido não existe nessa
//! fonte, é erro: nunca se tenta outra fonte em silêncio (revisão do Codex, 21/12/2026).

use crate::{acao, contexto_abas, elementos, hypr};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Quanto texto volta ao modelo. A cópia (`--copiar`) leva o texto inteiro, sem corte.
const MOSTRAR: usize = 20_000;
const TERMINAIS: [&str; 8] = ["zed", "foot", "alacritty", "kitty", "ghostty", "wezterm", "tuios", "operador"];

/// Todas as posições (bytes) de `trecho` em `t`, sem diferenciar maiúsculas.
fn ocorrencias(t: &str, trecho: &str) -> Vec<(usize, usize)> {
    let alvo: Vec<char> = trecho.trim().chars().flat_map(char::to_lowercase).collect();
    if alvo.is_empty() {
        return Vec::new();
    }
    // Cada caractere do texto em minúsculas, com a posição do original.
    let cs: Vec<(usize, usize, char)> =
        t.char_indices().flat_map(|(i, c)| c.to_lowercase().map(move |m| (i, i + c.len_utf8(), m))).collect();
    (0..cs.len().saturating_sub(alvo.len() - 1))
        .filter(|&i| (0..alvo.len()).all(|k| cs[i + k].2 == alvo[k]))
        .map(|i| (cs[i].0, cs[i + alvo.len() - 1].1))
        .collect()
}

/// Recorta "DE ... ATE" (ou só "DE", daí em diante). As marcas têm de existir e estar em
/// ordem; vale o par mais recente em que ATE vem depois de DE.
fn recortar<'a>(t: &'a str, filtro: &str) -> Result<&'a str> {
    let filtro = filtro.trim();
    if filtro.is_empty() {
        return Ok(t);
    }
    let (de, ate) = filtro.split_once(" ... ").unwrap_or((filtro, ""));
    let inicios = ocorrencias(t, de);
    ensure!(!inicios.is_empty(), "não achei \"{}\" no texto; chame `op texto` sem trecho para ver o que há", de.trim());
    if ate.trim().is_empty() {
        return Ok(&t[inicios[inicios.len() - 1].0..]);
    }
    let fins = ocorrencias(t, ate);
    ensure!(!fins.is_empty(), "não achei \"{}\" no texto; chame `op texto` sem trecho para ver o que há", ate.trim());
    for (ini, fim_de) in inicios.iter().rev() {
        if let Some((_, fim)) = fins.iter().find(|(i, _)| i >= fim_de) {
            return Ok(&t[*ini..*fim]);
        }
    }
    bail!("achei as duas marcas, mas \"{}\" não vem depois de \"{}\"", ate.trim(), de.trim())
}

fn mostrar(t: &str) -> (String, bool) {
    let total = t.chars().count();
    if total <= MOSTRAR {
        return (t.to_string(), false);
    }
    // Longo demais para o modelo: mostra o fim, que é o mais recente.
    (t.chars().skip(total - MOSTRAR).collect(), true)
}

fn copiar_para_area(t: &str) -> Result<()> {
    use std::io::Write;
    let mut f = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .spawn()
        .context("falta o wl-copy")?;
    f.stdin.take().context("wl-copy sem entrada")?.write_all(t.as_bytes())?;
    ensure!(f.wait()?.success(), "o wl-copy falhou; nada foi copiado");
    Ok(())
}

/// Recortes simples da saída, para o modelo não precisar de `head`, `tail` ou `grep`.
#[derive(Default)]
pub struct Corte {
    /// Só os primeiros N caracteres.
    pub inicio: Option<usize>,
    /// Só os últimos N caracteres.
    pub fim: Option<usize>,
    /// Só as linhas que contêm este texto (sem diferenciar maiúsculas).
    pub contem: Option<String>,
}

impl Corte {
    fn aplicar(&self, t: &str) -> String {
        let mut t = match &self.contem {
            Some(c) if !c.trim().is_empty() => {
                let c = c.trim().to_lowercase();
                t.lines().filter(|l| l.to_lowercase().contains(&c)).collect::<Vec<_>>().join("\n")
            }
            _ => t.to_string(),
        };
        if let Some(n) = self.inicio {
            t = t.chars().take(n).collect();
        }
        if let Some(n) = self.fim {
            let total = t.chars().count();
            t = t.chars().skip(total.saturating_sub(n)).collect();
        }
        t
    }
}

/// Junta duas leituras da mesma página feitas em alturas diferentes: acha o maior bloco de
/// linhas que a nova leitura repete do fim do que já foi juntado e emenda dali em diante.
/// Devolve `false` quando não houve emenda (a rolagem pulou texto ou a página trocou tudo).
pub fn emendar(junto: &mut Vec<String>, nova: &[String]) -> bool {
    if junto.is_empty() {
        junto.extend_from_slice(nova);
        return true;
    }
    let cauda = junto.len().saturating_sub(400);
    let (mut melhor, mut fim_j, mut fim_n) = (0usize, 0usize, 0usize);
    // Maior bloco comum contíguo (programação dinâmica em duas linhas).
    let mut anterior = vec![0usize; nova.len() + 1];
    for i in cauda..junto.len() {
        let mut atual = vec![0usize; nova.len() + 1];
        for (k, linha) in nova.iter().enumerate() {
            if junto[i] == *linha && !linha.trim().is_empty() {
                atual[k + 1] = anterior[k] + 1;
                // No empate, fica o bloco mais ao fim do que já foi juntado.
                if atual[k + 1] >= melhor {
                    (melhor, fim_j, fim_n) = (atual[k + 1], i + 1, k + 1);
                }
            }
        }
        anterior = atual;
    }
    if melhor < 2 {
        junto.extend_from_slice(nova);
        return false;
    }
    junto.truncate(fim_j);
    junto.extend_from_slice(&nova[fim_n..]);
    true
}

fn rolar_ponteiro(passos: i64) {
    let _ = Command::new("wlrctl").args(["pointer", "scroll", &passos.to_string(), "0"]).status();
}

/// Lê a página até o texto parar de mudar (no máximo `ate`), e devolve as linhas.
fn ler_assentado(endereco: &str, antes: Option<&str>, ate: Duration) -> Result<Vec<String>> {
    let inicio = Instant::now();
    let mut ultimo = String::new();
    loop {
        let (t, _) = elementos::texto_pagina(Some(endereco), Duration::from_millis(2500))?;
        let mudou = antes.is_none_or(|a| a != t);
        if (t == ultimo && (mudou || inicio.elapsed() > Duration::from_millis(450))) || inicio.elapsed() > ate {
            return Ok(t.lines().map(|l| l.trim_end().to_string()).collect());
        }
        ultimo = t;
        std::thread::sleep(Duration::from_millis(110));
    }
}

/// Leitura depois de rolar para baixo: confere se mudou e espera a página parar de trocar.
fn ler_descendo(endereco: &str, anterior: &[String]) -> Result<Vec<String>> {
    let ler = || -> Result<Vec<String>> {
        let (t, _) = elementos::texto_pagina(Some(endereco), Duration::from_millis(2500))?;
        Ok(t.lines().map(|l| l.trim_end().to_string()).collect())
    };
    let mut nova = ler()?;
    if nova == anterior {
        std::thread::sleep(Duration::from_millis(180));
        nova = ler()?;
        if nova == anterior {
            return Ok(nova);
        }
    }
    // Mudou: só vale quando duas leituras seguidas batem (a página pode estar no meio da troca).
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(50));
        let de_novo = ler()?;
        if de_novo == nova {
            break;
        }
        nova = de_novo;
    }
    Ok(nova)
}

/// `op texto --tudo`: página longa, que só mantém no ar o que está na tela (ChatGPT,
/// WhatsApp, listas infinitas). Sobe até o começo, desce lendo e emenda as leituras.
fn ler_rolando(endereco: Option<&str>) -> Result<(String, String, String, bool)> {
    acao::verificar_pausa()?;
    let janela = match endereco {
        Some(e) => hypr::janelas()?.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
        None => hypr::janela_ativa()?.context("nenhuma janela em foco")?,
    };
    ensure!(contexto_abas::e_navegador(&janela.class), "`--tudo` só vale para página do navegador");
    let e = janela.address.clone();
    hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{e}"))))?;
    let (cx, cy) = (janela.at[0] + janela.size[0] * 55 / 100, janela.at[1] + janela.size[1] / 2);
    hypr::despachar(&format!("hl.dsp.cursor.move({{ x = {cx}, y = {cy} }})"))?;
    std::thread::sleep(Duration::from_millis(120));
    let prazo = Instant::now() + Duration::from_secs(90);

    // Sobe até o começo: para quando duas subidas seguidas não mudam nada.
    let mut atual = ler_assentado(&e, None, Duration::from_millis(600))?;
    let mut iguais = 0;
    // Quatro subidas sem novidade, com quase um segundo de paciência em cada: conversas longas
    // carregam as mensagens antigas aos poucos.
    while iguais < 4 && Instant::now() < prazo {
        rolar_ponteiro(-240);
        std::thread::sleep(Duration::from_millis(if iguais > 0 { 500 } else { 0 }));
        let nova = ler_assentado(&e, Some(&atual.join("\n")), Duration::from_millis(2500))?;
        iguais = if nova == atual { iguais + 1 } else { 0 };
        atual = nova;
    }

    // Desce lendo. O passo se ajusta sozinho: cresce enquanto as leituras se emendam com
    // folga e, quando uma leitura não emenda (pulou texto), volta atrás e tenta com a metade.
    let mut junto: Vec<String> = Vec::new();
    emendar(&mut junto, &atual);
    // Moldura da página (menus, barra lateral, rodapé): o que se repete igual no começo e no
    // fim de todas as leituras. Sai do resultado quando houve mais de uma leitura diferente.
    let (mut cabeca, mut pe, mut distintas) = (atual.clone(), atual.clone(), 1u32);
    let mut moldura = |nova: &[String]| {
        let c = cabeca.iter().zip(nova).take_while(|(a, b)| a == b).count();
        cabeca.truncate(c);
        let p = pe.iter().rev().zip(nova.iter().rev()).take_while(|(a, b)| a == b).count();
        pe = pe.split_off(pe.len() - p);
    };
    let (mut passo, mut iguais, mut lacunas, mut leituras) = (6i64, 0, 0u32, 1u32);
    while iguais < 3 && Instant::now() < prazo && leituras < 600 {
        rolar_ponteiro(passo);
        std::thread::sleep(Duration::from_millis(90));
        let nova = ler_descendo(&e, &atual)?;
        leituras += 1;
        if nova == atual {
            iguais += 1;
            passo = (passo * 2).min(120);
            continue;
        }
        iguais = 0;
        moldura(&nova);
        distintas += 1;
        let antes = junto.len();
        let mut tentativa = junto.clone();
        if emendar(&mut tentativa, &nova) {
            let novas = tentativa.len().saturating_sub(antes);
            junto = tentativa;
            // Pouca novidade por leitura: dá para rolar mais de cada vez.
            if novas * 3 < nova.len() {
                passo = (passo * 2).min(120);
            }
            atual = nova;
        } else if passo > 1 {
            rolar_ponteiro(-passo);
            std::thread::sleep(Duration::from_millis(90));
            passo = (passo / 2).max(1);
            atual = ler_descendo(&e, &nova)?;
            leituras += 1;
        } else {
            lacunas += 1;
            junto = tentativa;
            atual = nova;
        }
    }
    if distintas >= 3 {
        let (c, p) = (cabeca.len(), pe.len());
        if junto.len() > c + p && junto[..c] == cabeca[..] && junto[junto.len() - p..] == pe[..] {
            junto = junto[c..junto.len() - p].to_vec();
        }
    }
    let fonte = format!("página do navegador, lida rolando do começo ao fim ({leituras} leituras{})", if lacunas > 0 { format!(", {lacunas} emenda(s) sem sobreposição") } else { String::new() });
    Ok((fonte, e, junto.join("\n"), Instant::now() >= prazo || lacunas > 0))
}

/// `op texto [--janela ALVO] [--linhas N] [--tudo] [--copiar] [--inicio N] [--fim N] [--contem X] [DE ... ATE]`
pub fn texto(endereco: Option<&str>, linhas: usize, filtro: &str, copiar: bool, tudo: bool, corte: &Corte) -> Result<Value> {
    if copiar {
        acao::verificar_pausa()?;
    }
    let (fonte, janela, inteiro, parcial) = if tudo { ler_rolando(endereco)? } else { ler(endereco, linhas, !filtro.trim().is_empty())? };
    let trecho = recortar(&inteiro, filtro)?;
    let n = trecho.chars().count();
    if tudo && !copiar {
        // Texto longo demais para caber na resposta: fica também em arquivo, para ler por partes.
        let arq = acao::pasta_estado().join("pagina.txt");
        let _ = std::fs::write(&arq, trecho);
        let (t, cortado) = mostrar(&corte.aplicar(trecho));
        return Ok(json!({ "ok": true, "fonte": fonte, "janela": janela, "caracteres": n, "arquivo": arq, "parcial": parcial, "cortado_na_resposta": cortado, "texto": t }));
    }
    let mut v = json!({ "ok": true, "fonte": fonte, "janela": janela, "caracteres": n });
    if copiar {
        ensure!(n > 0, "o trecho está vazio; nada foi copiado");
        copiar_para_area(trecho)?;
        // O texto inteiro foi para a área de transferência; ao modelo, só começo e fim.
        v["copiado"] = json!(n);
        v["parcial"] = json!(parcial);
        v["texto"] = if n > 400 {
            let ini: String = trecho.chars().take(160).collect();
            let fim: String = trecho.chars().skip(n - 160).collect();
            json!(format!("{ini} […] {fim}"))
        } else {
            json!(trecho)
        };
    } else {
        let recortado = corte.aplicar(trecho);
        let (t, cortado) = mostrar(&recortado);
        v["parcial"] = json!(parcial || cortado);
        v["texto"] = json!(t);
    }
    Ok(v)
}

/// Devolve (fonte, endereço da janela, texto inteiro, leitura parcial?).
fn ler(endereco: Option<&str>, linhas: usize, com_trecho: bool) -> Result<(String, String, String, bool)> {
    let janela = match endereco {
        Some(e) => hypr::janelas()?.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
        None => hypr::janela_ativa()?.context("nenhuma janela em foco")?,
    };
    let classe = janela.class.to_lowercase();
    if contexto_abas::e_navegador(&janela.class) {
        let (t, parcial) = elementos::texto_pagina(Some(&janela.address), Duration::from_millis(2500))?;
        return Ok(("página do navegador".into(), janela.address, t, parcial));
    }
    ensure!(
        TERMINAIS.iter().any(|t| classe.contains(t)),
        "não sei ler texto desta janela ({}); use `op ver`",
        janela.class
    );
    // Terminal ou Zed: o painel em foco do tuios. Se nele roda um agente, o tuios sabe a
    // conversa exata, e as respostas inteiras vêm do registro dela.
    let sessao = sessao_tuios()?;
    let painel = tuios_json(&["get-window", "-s", &sessao, "--json"])?;
    let id = painel["id"].as_str().context("o tuios não informou o painel em foco")?.to_string();
    let estado = tuios_json(&["get-agent-state", "-s", &sessao, "-w", &id, "--json"]).unwrap_or(Value::Null);
    if estado["harness_id"] == "claude-code"
        && let Some(conversa) = estado["agent_session_id"].as_str().filter(|c| !c.is_empty())
    {
        // Sem trecho, as 12 mais recentes; com trecho, procura mais para trás.
        let t = respostas_claude(conversa, if com_trecho { 80 } else { 12 })?;
        let nome = painel["title"].as_str().unwrap_or_default();
        return Ok((format!("últimas respostas do Claude Code no painel em foco ({nome})"), janela.address, t, false));
    }
    let n = if com_trecho { linhas.max(3000) } else { linhas };
    let o = Command::new("tuios")
        .args(["capture-pane", "-s", &sessao, "-w", &id, "--scrollback", "--lines", &n.to_string(), "--unwrap", "--trim"])
        .env_remove("TUIOS_PANE_ID")
        .env_remove("TUIOS_SESSION")
        .output()
        .context("não consegui chamar o tuios")?;
    ensure!(o.status.success(), "o tuios não devolveu o painel em foco");
    let bruto = String::from_utf8_lossy(&o.stdout);
    let limpo: String = bruto.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    Ok(("painel de terminal em foco (tuios)".into(), janela.address, limpo, false))
}

fn tuios_json(args: &[&str]) -> Result<Value> {
    let o = Command::new("tuios")
        .args(args)
        .env_remove("TUIOS_PANE_ID")
        .env_remove("TUIOS_SESSION")
        .output()
        .context("não consegui chamar o tuios")?;
    ensure!(o.status.success(), "o tuios recusou: {}", String::from_utf8_lossy(&o.stderr).trim());
    Ok(serde_json::from_slice(&o.stdout)?)
}

/// A sessão do tuios que está sendo exibida (a primeira com cliente ligado).
fn sessao_tuios() -> Result<String> {
    if let Ok(s) = std::env::var("OP_TUIOS_SESSAO") {
        return Ok(s);
    }
    let clientes = tuios_json(&["list-clients", "--json"])?;
    let mut nomes: Vec<&str> =
        clientes.as_array().into_iter().flatten().filter_map(|c| c["session"].as_str()).filter(|s| !s.is_empty()).collect();
    nomes.dedup();
    match nomes.as_slice() {
        [uma] => Ok(uma.to_string()),
        [] => bail!("não há sessão do tuios aberta para ler"),
        varias => bail!("há mais de uma sessão do tuios aberta ({}); diga qual", varias.join(", ")),
    }
}

/// `op copiado`: o texto que está na área de transferência.
pub fn copiado() -> Result<Value> {
    let tipos = Command::new("wl-paste").arg("-l").output().context("falta o wl-paste")?;
    let tipos = String::from_utf8_lossy(&tipos.stdout).to_string();
    if !tipos.lines().any(|l| l.starts_with("text/")) {
        let lista: Vec<&str> = tipos.lines().take(6).collect();
        return Ok(json!({ "ok": true, "texto": "", "nota": "a área de transferência não tem texto", "tipos": lista }));
    }
    let o = Command::new("wl-paste").args(["-n", "--type", "text"]).output()?;
    ensure!(o.status.success(), "o wl-paste falhou");
    let inteiro = String::from_utf8_lossy(&o.stdout);
    let (t, cortado) = mostrar(&inteiro);
    Ok(json!({ "ok": true, "parcial": cortado, "caracteres": inteiro.chars().count(), "texto": t }))
}

/// As últimas respostas em texto de uma conversa do Claude Code, da mais antiga para a
/// mais nova, pelo identificador exato da conversa.
fn respostas_claude(conversa: &str, quantas: usize) -> Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    ensure!(conversa.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "identificador de conversa inválido");
    let raiz = PathBuf::from(std::env::var("HOME")?).join(".claude/projects");
    let caminho = std::fs::read_dir(&raiz)?
        .flatten()
        .map(|p| p.path().join(format!("{conversa}.jsonl")))
        .find(|p| p.is_file())
        .context("não achei o registro da conversa do painel em foco")?;
    let mut f = std::fs::File::open(caminho)?;
    let tam = f.metadata()?.len();
    f.seek(SeekFrom::Start(tam.saturating_sub(3_000_000)))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    let cauda = String::from_utf8_lossy(&bytes);
    let mut respostas: Vec<String> = Vec::new();
    for linha in cauda.lines() {
        let Ok(v) = serde_json::from_str::<Value>(linha) else { continue };
        if v["type"] != "assistant" || v["isSidechain"] == true {
            continue;
        }
        for bloco in v["message"]["content"].as_array().into_iter().flatten() {
            if bloco["type"] == "text"
                && let Some(t) = bloco["text"].as_str()
                && !t.trim().is_empty()
            {
                respostas.push(t.trim().to_string());
            }
        }
    }
    ensure!(!respostas.is_empty(), "a conversa do painel em foco ainda não tem respostas");
    let n = respostas.len();
    Ok(respostas[n.saturating_sub(quantas)..].join("\n\n-----\n\n"))
}

#[cfg(test)]
mod testes {
    use super::recortar;

    #[test]
    fn recorta_de_ate() {
        let t = "Lixo antes. A gestão cabe numa ideia. Meio. Faço depois? Rodapé";
        assert_eq!(recortar(t, "a gestão ... faço depois?").unwrap(), "A gestão cabe numa ideia. Meio. Faço depois?");
        assert_eq!(recortar(t, "meio").unwrap(), "Meio. Faço depois? Rodapé");
        assert_eq!(recortar(t, "").unwrap(), t);
        assert_eq!(recortar("ação e Ação final", "ação").unwrap(), "Ação final");
        assert!(recortar(t, "não existe").is_err());
        assert!(recortar(t, "meio ... não existe").is_err());
    }

    #[test]
    fn marca_de_inicio_repetida_depois_do_fim() {
        // O caso apontado pelo Codex: a última ocorrência de COMEÇO vem depois de FIM.
        let t = "COMEÇO\nResposta correta\nFIM\n\nOutra mensagem com COMEÇO\nTexto que não deveria ser copiado";
        assert_eq!(recortar(t, "começo ... fim").unwrap(), "COMEÇO\nResposta correta\nFIM");
        assert!(recortar("FIM depois COMEÇO", "começo ... fim").is_err());
    }
}

/// `op assentar [--contem TRECHO] [--ate MS] [--janela ALVO]`: espera a página reagir ao
/// que acabou de ser feito, no lugar de um `sleep` de tamanho chutado. Volta assim que o
/// texto da página contém TRECHO, ou assim que ele muda e para de mudar; se nada mudar em
/// 800 ms, volta dizendo isso. Teto de `--ate` (padrão 4000 ms).
pub fn assentar(endereco: Option<&str>, contem: Option<&str>, ate_ms: u64) -> Result<Value> {
    use std::time::{Duration, Instant};
    let t = Instant::now();
    let teto = Duration::from_millis(ate_ms.clamp(300, 20_000));
    let quer = contem.map(|c| c.to_lowercase());
    let ler = || crate::elementos::texto_pagina(endereco, Duration::from_millis(900)).map(|(t, _)| t);
    let Ok(primeiro) = ler() else {
        // Janela sem texto legível (não é página de navegador): uma espera curta e pronto.
        std::thread::sleep(Duration::from_millis(500));
        return Ok(json!({ "ok": true, "mudou": null, "ms": t.elapsed().as_millis() as u64, "nota": "janela sem texto legível; esperei meio segundo" }));
    };
    let achou = |txt: &str| quer.as_ref().is_some_and(|q| txt.to_lowercase().contains(q));
    if achou(&primeiro) {
        return Ok(json!({ "ok": true, "contem": true, "ms": t.elapsed().as_millis() as u64 }));
    }
    let mut anterior = primeiro.clone();
    let mut mudou = false;
    while t.elapsed() < teto {
        std::thread::sleep(Duration::from_millis(120));
        let Ok(agora) = ler() else { continue };
        if achou(&agora) {
            return Ok(json!({ "ok": true, "contem": true, "ms": t.elapsed().as_millis() as u64 }));
        }
        if agora != primeiro {
            // Mudou; pronto quando duas leituras seguidas saem iguais.
            if mudou && agora == anterior && quer.is_none() {
                return Ok(json!({ "ok": true, "mudou": true, "ms": t.elapsed().as_millis() as u64 }));
            }
            mudou = true;
        } else if !mudou && quer.is_none() && t.elapsed() > Duration::from_millis(800) {
            return Ok(json!({ "ok": true, "mudou": false, "ms": t.elapsed().as_millis() as u64, "nota": "a página não mudou" }));
        }
        anterior = agora;
    }
    Ok(json!({ "ok": quer.is_none(), "mudou": mudou, "contem": false, "ms": t.elapsed().as_millis() as u64, "nota": "tempo esgotado" }))
}

#[cfg(test)]
mod testes_emenda {
    use super::emendar;

    fn l(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn emenda_leituras_com_cabecalho_e_rodape_repetidos() {
        let mut junto = Vec::new();
        assert!(emendar(&mut junto, &l(&["Menu", "Chats", "m1", "m2", "m3", "Pergunte algo"])));
        assert!(emendar(&mut junto, &l(&["Menu", "Chats", "m2", "m3", "m4", "m5", "Pergunte algo"])));
        assert!(emendar(&mut junto, &l(&["Menu", "Chats", "m4", "m5", "m6", "Pergunte algo"])));
        assert_eq!(junto, l(&["Menu", "Chats", "m1", "m2", "m3", "m4", "m5", "m6", "Pergunte algo"]));
    }

    #[test]
    fn sem_sobreposicao_junta_tudo_e_avisa() {
        let mut junto = l(&["a", "b", "c"]);
        assert!(!emendar(&mut junto, &l(&["x", "y"])));
        assert_eq!(junto.len(), 5);
    }
}
