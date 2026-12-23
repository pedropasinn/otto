//! Tarefas frequentes em um comando só, para o modelo não gastar uma rodada por passo:
//! `op pesquisar`, `op mensagem` e `op fim`. Cada passo roda o próprio `op`, então valem
//! as mesmas travas dos comandos avulsos (freio, Enter de envio, prévia).
use crate::acao::pasta_estado;
use crate::{contexto_abas, hypr};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn op(args: &[&str]) -> Result<Value> {
    let eu = std::env::current_exe()?.to_string_lossy().trim_end_matches(" (deleted)").to_string();
    // A saída vai para um arquivo, não para um cano: alguns comandos deixam um processo de
    // apoio rodando, que seguraria o cano aberto e travaria a leitura.
    let arq = pasta_estado().join(format!("receita-{}.json", std::process::id()));
    let saida = std::fs::File::create(&arq)?;
    let status = std::process::Command::new(eu)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(saida)
        .stderr(std::process::Stdio::null())
        .status()
        .context("não consegui rodar o op")?;
    let v: Value = std::fs::read(&arq).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let _ = std::fs::remove_file(&arq);
    if !status.success() || v["ok"] == false {
        bail!("{}: {}", args.first().copied().unwrap_or("op"), v["erro"].as_str().unwrap_or("falhou"));
    }
    Ok(v)
}

fn codificar(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

/// Endereço de busca de cada site conhecido; o que não está aqui cai no Google.
pub fn endereco_de_busca(site: &str, termo: &str) -> (String, String) {
    let s = crate::apps::normalizar(site).to_lowercase();
    let q = codificar(termo.trim());
    let (nome, base) = match s.as_str() {
        "youtube" | "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "drive" | "google drive" | "meu drive" => ("Drive", "https://drive.google.com/drive/search?q="),
        "gmail" | "email" | "e-mail" => ("Gmail", "https://mail.google.com/mail/u/0/#search/"),
        "maps" | "mapa" | "mapas" | "google maps" => ("Maps", "https://www.google.com/maps/search/"),
        "wikipedia" => ("Wikipédia", "https://pt.wikipedia.org/w/index.php?search="),
        "github" => ("GitHub", "https://github.com/search?q="),
        "amazon" => ("Amazon", "https://www.amazon.com.br/s?k="),
        "mercado livre" | "mercadolivre" => ("Mercado Livre", "https://lista.mercadolivre.com.br/"),
        "imagens" | "google imagens" => ("Google Imagens", "https://www.google.com/search?tbm=isch&q="),
        _ => ("Google", "https://www.google.com/search?q="),
    };
    (nome.to_string(), format!("{base}{q}"))
}

/// `op pesquisar SITE "TERMO"`: abre a busca do site numa aba nova do navegador em uso.
pub fn pesquisar(args: &[String]) -> Result<Value> {
    ensure!(args.len() >= 2, "use: op pesquisar SITE \"o que procurar\" (sites: google, youtube, drive, gmail, maps, wikipedia, github, amazon)");
    let (nome, url) = endereco_de_busca(&args[0], &args[1..].join(" "));
    let nav = match hypr::janela_ativa()?.filter(|j| contexto_abas::e_navegador(&j.class)) {
        Some(j) => j,
        None => hypr::janelas()?.into_iter().find(|j| contexto_abas::e_navegador(&j.class)).context("não há navegador aberto")?,
    };
    op(&["--cru", "focar", &nav.address])?;
    if contexto_abas::abrir_url(&nav, &url).is_err() {
        let lote = json!([{ "focar": nav.address }, { "tecla": "ctrl+t" }, { "digitar": url }, { "tecla": "enter" }]).to_string();
        op(&["--cru", "lote", &lote])?;
    }
    // A página de resultados demora mais que um clique: espera o texto aparecer e parar.
    let r = op(&["assentar", "--ate", "5000"]).unwrap_or(Value::Null);
    let t = op(&["texto", "--inicio", "700"]).unwrap_or(Value::Null);
    Ok(json!({ "ok": true, "site": nome, "termo": args[1..].join(" "), "carregou": r["mudou"], "tela": t["texto"] }))
}

/// O campo de mensagem aberto para esse destinatário, se houver: o nome do campo.
fn campo_da_conversa(janela: &str, para: &str) -> Option<String> {
    let alvo = crate::apps::normalizar(para).to_lowercase();
    crate::elementos::campos_editaveis(Some(janela)).ok()?.into_iter().find_map(|c| {
        let nome = c["nome"].as_str().unwrap_or("").to_string();
        let n = crate::apps::normalizar(&nome).to_lowercase();
        let _ = &alvo;
        (n.contains("mensagem") && !matches!(crate::envio::casa_conversa(&nome, para), crate::envio::Casa::Outra(_) | crate::envio::Casa::SemNome)).then_some(nome)
    })
}

fn tecla_na(janela: &str, mods: &str, tecla: &str) -> Result<()> {
    hypr::despachar(&format!(
        "hl.dsp.send_shortcut({{ mods = {}, key = {}, window = {} }})",
        hypr::lua_str(mods),
        hypr::lua_str(tecla),
        hypr::lua_str(&format!("address:{janela}"))
    ))
}

fn area(texto: Option<&str>) -> String {
    use std::io::Write;
    match texto {
        None => std::process::Command::new("wl-paste").args(["-n", "--type", "text"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default(),
        Some(t) => {
            if let Ok(mut f) = std::process::Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn() {
                if let Some(mut e) = f.stdin.take() {
                    let _ = e.write_all(t.as_bytes());
                }
                let _ = f.wait();
            }
            String::new()
        }
    }
}

/// `op mensagem --para "NOME" "TEXTO" [--enviar]`: WhatsApp no navegador. Abre a conversa,
/// confere pelo nome do campo que é a certa, deixa o texto e registra a prévia. Com
/// `--enviar`, envia se a fala do usuário mandou enviar.
pub fn mensagem(args: &[String]) -> Result<Value> {
    let mut r = args.to_vec();
    let para = r.iter().position(|x| x == "--para").map(|i| { r.remove(i); r.remove(i) }).filter(|p| !p.trim().is_empty())
        .context("use: op mensagem --para \"NOME\" \"TEXTO\"")?;
    let direto = r.iter().position(|x| x == "--enviar").map(|i| r.remove(i)).is_some();
    let texto = r.join(" ");
    ensure!(!texto.trim().is_empty(), "falta o texto da mensagem");
    crate::acao::verificar_pausa()?;
    let aba = op(&["--cru", "aba", "WhatsApp"]).context("não achei a aba do WhatsApp; abra o WhatsApp no navegador")?;
    let janela = aba["janela"].as_str().context("sem janela do navegador")?.to_string();
    let mut campo = campo_da_conversa(&janela, &para);
    let esperar = |ms: u64| {
        let prazo = Instant::now() + Duration::from_millis(ms);
        loop {
            if let Some(c) = campo_da_conversa(&janela, &para) {
                return Some(c);
            }
            if Instant::now() >= prazo {
                return None;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    };
    // 1ª tentativa: a conversa está na lista da esquerda.
    if campo.is_none() && op(&["--cru", "acionar", &para, "--papel", "item", "--janela", &janela]).is_ok() {
        campo = esperar(1800);
    }
    // 2ª: "Nova conversa" abre a busca com o cursor nela; Enter abre o primeiro resultado.
    if campo.is_none() {
        op(&["--cru", "acionar", "Nova conversa", "--papel", "botao", "--janela", &janela])
            .context("não achei a conversa na lista nem o botão \"Nova conversa\" do WhatsApp")?;
        std::thread::sleep(Duration::from_millis(500));
        let antiga = area(None);
        area(Some(&para));
        tecla_na(&janela, "CTRL", "v")?;
        std::thread::sleep(Duration::from_millis(1100));
        tecla_na(&janela, "", "Return")?;
        campo = esperar(3000);
        area(Some(&antiga));
    }
    let Some(campo) = campo else {
        bail!("procurei \"{para}\" no WhatsApp, mas a conversa aberta não é essa; nada foi escrito. Veja a lista com `op ver` e abra a conversa certa.");
    };
    let rascunho = crate::elementos::rascunho(Some(&janela), Some(&campo)).map(|r| r.texto).unwrap_or_default();
    let antiga = area(None);
    area(Some(&texto));
    // Foca o campo pela acessibilidade, troca o que houver pelo texto e confere relendo.
    let colado = crate::elementos::colar_no_campo(Some(&janela), Some(&campo), &texto, |endereco| {
        tecla_na(endereco, "CTRL", "a")?;
        std::thread::sleep(Duration::from_millis(60));
        tecla_na(endereco, "CTRL", "v")
    });
    area(Some(&antiga));
    colado?;
    // A prévia mostra o que está no campo: se não for o texto pedido (colagem falhou, sobrou
    // rascunho antigo), para aqui em vez de oferecer ao usuário outra mensagem.
    let no_campo = crate::elementos::rascunho(Some(&janela), Some(&campo)).map(|r| r.texto).unwrap_or_default();
    ensure!(
        crate::elementos::mesmo_texto(&no_campo, &texto),
        "colei, mas o campo \"{campo}\" não ficou com o texto pedido (tem {} caracteres, esperava {}); nada foi enviado. Olhe com `op ver` antes de tentar de novo.",
        no_campo.chars().count(),
        texto.chars().count()
    );
    let p = if direto { op(&["previa", "--para", &para, "--enviar"])? } else { op(&["previa", "--para", &para])? };
    let havia = (!rascunho.is_empty() && !crate::elementos::mesmo_texto(&rascunho, &texto)).then_some(rascunho);
    if p["enviado"] == true {
        return Ok(json!({ "ok": true, "enviado": true, "conversa": campo, "texto": texto, "resultado": p["resultado"], "rascunho_substituido": havia }));
    }
    Ok(json!({ "ok": true, "enviado": false, "conversa": campo, "texto": texto, "rascunho_substituido": havia, "nota": "Prévia registrada; nada foi enviado. Pergunte ao usuário em uma frase se envia." }))
}

fn arquivo_fim() -> std::path::PathBuf {
    pasta_estado().join("fim.json")
}

/// `op fim "FRASE"`: último comando de um pedido simples que deu certo. A frase vira a
/// resposta ao usuário e o turno acaba ali, sem mais uma rodada do modelo.
pub fn fim(args: &[String]) -> Result<Value> {
    if args.first().map(String::as_str) == Some("--hook") {
        // Chamado depois de cada comando: só age se o comando terminou com `op fim`.
        let Ok(t) = std::fs::read_to_string(arquivo_fim()) else { return Ok(json!({})) };
        let _ = std::fs::remove_file(arquivo_fim());
        let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
        let recente = (crate::escuta::agora_ms() as u64).saturating_sub(v["quando_ms"].as_u64().unwrap_or(0)) < 8000;
        let frase = v["frase"].as_str().unwrap_or("").to_string();
        if !recente || frase.is_empty() || crate::envio::pendente().is_some() {
            return Ok(json!({}));
        }
        crate::tempo::marcar("resposta", json!({ "estado": "pronto", "via": "fim" }));
        let _ = crate::hud::comando(&["pronto".to_string(), frase.clone()]);
        return Ok(json!({ "continue": false, "stopReason": frase, "suppressOutput": true }));
    }
    let frase = args.join(" ");
    ensure!(!frase.trim().is_empty(), "use: op fim \"frase curta do que foi feito\"");
    std::fs::write(arquivo_fim(), json!({ "frase": frase.trim(), "quando_ms": crate::escuta::agora_ms() as u64 }).to_string())?;
    Ok(json!({ "ok": true, "fim": true }))
}

/// O que mudou na página depois de uma ação, para o modelo não precisar de `op assentar`
/// e `op texto` em seguida. `antes` é (janela, texto) lido antes da ação.
pub fn foto_antes() -> Option<(String, String)> {
    let j = hypr::janela_ativa().ok()??;
    if !contexto_abas::e_navegador(&j.class) {
        return None;
    }
    let (t, _) = crate::elementos::texto_pagina(Some(&j.address), Duration::from_millis(1500)).ok()?;
    Some((j.address, t))
}

pub fn o_que_mudou(antes: Option<(String, String)>) -> Option<Value> {
    let j = hypr::janela_ativa().ok()??;
    if !contexto_abas::e_navegador(&j.class) {
        return None;
    }
    let base = antes.filter(|(e, _)| *e == j.address).map(|(_, t)| t);
    let inicio = Instant::now();
    let ler = || crate::elementos::texto_pagina(Some(&j.address), Duration::from_millis(1500)).map(|(t, _)| t).unwrap_or_default();
    let mut atual = ler();
    // Espera a página reagir: mudou e parou, ou 300 ms sem mudança nenhuma.
    loop {
        let mudou = base.as_ref().is_none_or(|b| *b != atual);
        if (!mudou && inicio.elapsed() > Duration::from_millis(300)) || inicio.elapsed() > Duration::from_millis(1800) {
            break;
        }
        std::thread::sleep(Duration::from_millis(110));
        let de_novo = ler();
        if mudou && de_novo == atual {
            break;
        }
        atual = de_novo;
    }
    let titulo = hypr::janela_ativa().ok().flatten().map(|j| j.title).unwrap_or_default();
    let Some(base) = base else {
        return Some(json!({ "janela": titulo, "mudou": true, "texto": atual.chars().take(500).collect::<String>() }));
    };
    if base == atual {
        return Some(json!({ "janela": titulo, "mudou": false }));
    }
    let velhas: std::collections::HashSet<&str> = base.lines().collect();
    let novas: Vec<&str> = atual.lines().filter(|l| !l.trim().is_empty() && !velhas.contains(l)).collect();
    let novo: String = novas.join("\n").chars().take(600).collect();
    Some(json!({ "janela": titulo, "mudou": true, "novo": novo, "espera_ms": inicio.elapsed().as_millis() as u64 }))
}

/// Pausa ou volta a tocar pelos reprodutores de mídia do sistema (MPRIS), sem depender de
/// qual janela está em foco. Devolve se havia algo para mexer.
pub fn midia(tocar: bool) -> Result<bool> {
    crate::acao::verificar_pausa()?;
    let bus = |args: &[&str]| std::process::Command::new("busctl").arg("--user").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let nomes: Vec<String> = bus(&["list", "--no-legend"]).lines().filter_map(|l| l.split_whitespace().next()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).map(str::to_string).collect();
    let (quer, metodo) = if tocar { ("Paused", "Play") } else { ("Playing", "Pause") };
    let mut mexeu = false;
    for n in nomes {
        let estado = bus(&["get-property", &n, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", "PlaybackStatus"]);
        if estado.contains(quer) {
            bus(&["call", &n, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", metodo]);
            mexeu = true;
        }
    }
    Ok(mexeu)
}
