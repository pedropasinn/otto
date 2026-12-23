//! `op`: mãos e olhos para o Otto (Claude ou Codex) controlar o Omarchy/Hyprland.
//!
//! Coordenadas: as de `op ver`, que captura o monitor em escala 1 (tamanho lógico).
//! Assim cada pixel da imagem é um ponto do Hyprland, sem conversão.

mod acao;
mod letra;
mod esboco;
mod referencia;
mod ponteiro;
mod modelos;
mod motor;
mod codex;
mod anexo;
mod apps;
mod contexto_abas;
mod baixar;
mod gravar;
mod agentes;
mod porteiro;
mod receitas;
mod som;
mod texto;
mod elementos;
mod envio;
mod escuta;
mod gancho;
mod hud;
mod serve;
mod sessao;
mod hypr;
mod marcas;
mod teclas;
mod tempo;
mod tentaculo;
mod mesa;
mod voz;

use acao::{Acao, Botao, Contexto, Direcao, Referencia, pasta_estado};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::io::Read;
use std::process::Command;
use std::time::Instant;

const AJUDA: &str = "\
op — controla o Omarchy/Hyprland pelo terminal

Ver:
  op ver [--qualidade N]        captura o monitor (JPEG) e lista as janelas; define as coordenadas
  op janelas                    lista as janelas (JSON)
  op apps [busca]               lista apps que `op abrir` encontra

Agir (coordenadas da última `op ver`):
  op clicar X Y [direito|meio] [duplo]
  op apontar X Y
  op digitar TEXTO…
  op tecla ATALHO               ex.: ctrl+t, enter, alt+esquerda, super+3
  op tecla-em ATALHO JANELA     manda o atalho a uma janela sem tirar o foco
  op rolar baixo|cima|esquerda|direita [N]
  op esperar MS
  op area N | op mover N        vai para a área N | manda a janela para a área N
  op focar ALVO | fechar | cheia | flutuar
  op abrir NOME                 abre (ou foca) um app: brave, arquivos, terminal…
  op lote [JSON|-]              várias ações de uma vez, validadas antes (JSON ou stdin)
  op escrever-mao X Y TEXTO [--tamanho PX]   escreve à mão com o ponteiro (letra do Slate; fórmulas em $…$)
  op desenhar JSON              figuras à mão: linha, seta, circulo, elipse, retangulo, ponto, caminho
  op site ENDEREÇO              vai para a aba do site ou abre numa aba nova do navegador
  op pesquisar SITE TERMO       busca no site (google, youtube, drive, gmail, maps…) em aba nova
  op voz FRASE [--sim]          comando direto em português, sem modelo (abre o brave, área três)

Para o usuário conferir no celular:
  op anexar ARQUIVO [--titulo T]   deixa um png, jpg, pdf, md ou txt na aba Arquivos do celular
  op anexar --tela [--titulo T]    captura a tela agora e anexa

Controle:
  op motor [claude|codex]       consulta ou troca o motor do próximo pedido
  op pausar [motivo] | op retomar

Sessão do operador (usados pelo Hyprland e pelo Claude Code, não pelo agente):
  op escuta iniciar | parar [--enviar MS]   tecla de voz global: repassa o Espaço segurado
  op terminal abrir PASTA | alternar        abre / mostra e esconde o terminal do operador
  op gancho                                 hook UserPromptSubmit (lê o JSON pelo stdin)

Opções: --seco (só valida e simula), --monitor NOME
";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Depois de agir no navegador, o comando já devolve o que mudou na página (`tela`),
    // para o modelo não gastar uma rodada só para ler. `--cru` desliga.
    let corte = limite_das_globais(&args);
    let cru = args[..corte].iter().position(|a| a == "--cru").map(|i| args.remove(i)).is_some() || std::env::var("OP_CRU").is_ok();
    let corte = limite_das_globais(&args);
    let seco_pedido = args[..corte].iter().any(|a| a == "--seco");
    let com_tela = !cru && !seco_pedido && matches!(args.first().map(String::as_str), Some("acionar" | "aba" | "lote" | "tecla" | "clicar" | "arrastar" | "colar" | "site"));
    let antes = if com_tela { receitas::foto_antes() } else { None };
    // Mede cada comando que o Otto roda (os de bastidor ficam de fora).
    let nome: String = args.iter().take(2).filter(|a| !a.starts_with('-') && a.len() < 24).cloned().collect::<Vec<_>>().join(" ");
    let medir = !matches!(args.first().map(String::as_str), Some("motor" | "modelo" | "modelos" | "_codex" | "gancho" | "porteiro" | "hud" | "escuta" | "sessao" | "serve" | "mudo" | "terminal" | "config" | "fim") | None);
    let inicio = std::time::Instant::now();
    let sub = args.first().cloned().unwrap_or_default();
    let mut r = rodar(args);
    if com_tela {
        if let (Ok(v), Some(t)) = (r.as_mut(), receitas::o_que_mudou(antes)) {
            if v.is_object() {
                v["tela"] = t;
            }
        }
    }
    if let Ok(v) = r.as_ref() {
        envio::marcar_leitura(sub.as_str(), v);
        if v["ok"] != false && !seco_pedido {
            envio::marcar_escrita(sub.as_str());
        }
    }
    if medir {
        tempo::marcar("op", json!({ "cmd": nome, "dur": inicio.elapsed().as_millis() as u64, "ok": r.is_ok(), "pedido": std::env::var("OP_PEDIDO_CODEX").ok() }));
    }
    match r {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            // Falha tem de sair como falha: `op lote … && op fim "Feito."` anunciava sucesso
            // de um lote que parou no meio.
            if v["ok"] == false && !seco_pedido {
                std::process::exit(1);
            }
        }
        Err(e) => {
            println!("{}", json!({ "ok": false, "erro": format!("{e:#}") }));
            std::process::exit(1);
        }
    }
}

fn referencia(monitor: Option<&str>) -> Result<Referencia> {
    let m = hypr::monitor(monitor)?;
    let (largura, altura) = m.logico();
    Ok(Referencia { monitor: m.name, x: m.x, y: m.y, largura, altura })
}

/// Usa a referência da última captura se ela ainda valer; senão, o monitor em foco.
fn referencia_atual(monitor: Option<&str>) -> Result<Referencia> {
    let atual = referencia(monitor)?;
    let salvo = std::fs::read_to_string(pasta_estado().join("estado.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Referencia>(&t).ok());
    if monitor.is_none() {
        if let Some(s) = salvo {
            if let Ok(r) = referencia(Some(&s.monitor)) {
                if r.largura == s.largura && r.altura == s.altura {
                    return Ok(r);
                }
            }
        }
    }
    Ok(atual)
}

fn tirar_opcao(args: &mut Vec<String>, nome: &str) -> Option<String> {
    let i = args.iter().position(|a| a == nome)?;
    if i + 1 < args.len() {
        let v = args.remove(i + 1);
        args.remove(i);
        Some(v)
    } else {
        None
    }
}

fn tirar_flag(args: &mut Vec<String>, nome: &str) -> bool {
    match args.iter().position(|a| a == nome) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn num<T: std::str::FromStr>(s: Option<&String>, o_que: &str) -> Result<T> {
    s.with_context(|| format!("falta {o_que}"))?
        .parse()
        .map_err(|_| anyhow::anyhow!("{o_que} inválido"))
}

/// Nos comandos que levam texto livre (o que o usuário ditou), as opções globais só valem
/// antes do subcomando: "--seco" ou "--monitor" dentro do texto são texto. Devolve onde
/// começa a parte que não se mexe.
fn limite_das_globais(args: &[String]) -> usize {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--monitor" | "--qualidade" => i += 2,
            a if a.starts_with("--") => i += 1,
            "digitar" | "mensagem" | "fim" | "voz" | "pesquisar" | "tentaculo" | "mesa" | "apelido" | "escrever-mao" | "escrever-mão" | "desenhar" | "desenhar-imagem" | "referencia" | "referência" => return (i + 1).min(args.len()),
            _ => return args.len(),
        }
    }
    args.len()
}

fn rodar(mut args: Vec<String>) -> Result<serde_json::Value> {
    let corte = limite_das_globais(&args);
    let literal = args.split_off(corte);
    let seco = tirar_flag(&mut args, "--seco");
    let monitor = tirar_opcao(&mut args, "--monitor").or_else(|| std::env::var("OP_MONITOR").ok());
    let qualidade: u8 = tirar_opcao(&mut args, "--qualidade").map(|q| q.parse()).transpose()?.unwrap_or(70);
    // `op digitar --agente NOME --seco`: o --seco logo depois do subcomando ainda é opção.
    let mut literal = literal;
    let seco = seco || (literal.first().is_some_and(|a| a == "--seco") && { literal.remove(0); true })
        || (literal.last().is_some_and(|a| a == "--seco") && literal.len() > 1 && literal.iter().any(|a| a == "--agente") && { literal.pop(); true });
    args.extend(literal);
    let Some(cmd) = args.first().cloned() else {
        print!("{AJUDA}");
        std::process::exit(0);
    };
    let resto = &args[1..];
    let a = |i: usize| resto.get(i);

    let acoes: Vec<Acao> = match cmd.as_str() {
        "ajuda" | "-h" | "--help" => {
            print!("{AJUDA}");
            std::process::exit(0);
        }
        "voz" => {
            let mut r: Vec<String> = resto.to_vec();
            let sim = tirar_flag(&mut r, "--sim");
            if r.is_empty() {
                bail!("falta a frase");
            }
            return voz::voz(&r.join(" "), sim, seco);
        }
        "motor" => return motor::comando(resto),
        "modelo" | "modelos" => return modelos::comando(resto),
        "_codex" => return motor::servir(),
        "gancho" => return gancho::gancho(),
        "rota" => return Ok(gancho::rota_a_seco(&args[1..].join(" "))),
        "porteiro" => return porteiro::porteiro(),
        "previa" | "prévia" => return envio::previa(resto),
        "colar" => {
            // `op colar [--janela ALVO] [NOME DO CAMPO]`: cola a área de transferência no campo
            // de mensagem da página, focando pela acessibilidade, e confere por releitura.
            acao::verificar_pausa()?;
            let mut r: Vec<String> = resto.to_vec();
            if let Some(agente) = tirar_opcao(&mut r, "--agente") {
                if seco {
                    return agentes::qual(&agente);
                }
                let o = std::process::Command::new("wl-paste").args(["-n", "--type", "text"]).output()?;
                return agentes::escrever(&agente, &String::from_utf8_lossy(&o.stdout));
            }
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            let nome = r.join(" ");
            let o = std::process::Command::new("wl-paste").args(["-n", "--type", "text"]).output()?;
            anyhow::ensure!(o.status.success() && !o.stdout.is_empty(), "a área de transferência não tem texto para colar");
            let esperado = String::from_utf8_lossy(&o.stdout).to_string();
            if seco {
                return Ok(serde_json::json!({ "ok": true, "seco": true, "colaria": esperado.chars().count() }));
            }
            // Zed e terminais não mostram os campos pela acessibilidade: cola pelo atalho, na
            // janela em foco (ou na indicada), e avisa que não deu para conferir.
            let alvo = match &janela {
                Some(e) => hypr::janelas()?.into_iter().find(|j| &j.address == e),
                None => hypr::janela_ativa()?,
            };
            if let Some(j) = alvo.filter(|j| !contexto_abas::e_navegador(&j.class)) {
                let classe = j.class.to_lowercase();
                let terminal = ["zed", "foot", "alacritty", "kitty", "ghostty", "wezterm", "tuios"].iter().any(|t| classe.contains(t));
                let (mods, nome_atalho) = if terminal { ("CTRL SHIFT", "ctrl+shift+v") } else { ("CTRL", "ctrl+v") };
                // No Wayland só a janela em foco lê a área de transferência.
                hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address))))?;
                std::thread::sleep(std::time::Duration::from_millis(150));
                hypr::despachar(&format!(
                    "hl.dsp.send_shortcut({{ mods = \"{mods}\", key = \"v\", window = {} }})",
                    hypr::lua_str(&format!("address:{}", j.address))
                ))?;
                return Ok(serde_json::json!({ "ok": true, "colado": esperado.chars().count(), "atalho": nome_atalho, "janela": j.address, "classe": j.class,
                    "conferido": false, "nota": "janela sem acessibilidade: colei pelo atalho onde o cursor estava; se precisar conferir, use `op ver`" }));
            }
            return elementos::colar_no_campo(janela.as_deref(), Some(nome.as_str()), &esperado, |endereco| {
                hypr::despachar(&format!(
                    "hl.dsp.send_shortcut({{ mods = \"CTRL\", key = \"v\", window = {} }})",
                    hypr::lua_str(&format!("address:{endereco}"))
                ))
            });
        }
        "inspecionar-campos" => {
            let mut r: Vec<String> = resto.to_vec();
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            return Ok(serde_json::json!({ "ok": true, "campos": elementos::campos_editaveis(janela.as_deref())? }));
        }
        "texto" | "copiado" => {
            let mut r: Vec<String> = resto.to_vec();
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            let linhas = tirar_opcao(&mut r, "--linhas").and_then(|n| n.parse::<usize>().ok()).unwrap_or(200);
            let copiar = r.iter().position(|x| x == "--copiar").map(|i| r.remove(i)).is_some();
            let tudo = r.iter().position(|x| x == "--tudo").map(|i| r.remove(i)).is_some();
            let num = |r: &mut Vec<String>, o: &str| tirar_opcao(r, o).and_then(|n| n.parse::<usize>().ok());
            let corte = texto::Corte { inicio: num(&mut r, "--inicio"), fim: num(&mut r, "--fim"), contem: tirar_opcao(&mut r, "--contem") };
            return if cmd == "copiado" { texto::copiado() } else { texto::texto(janela.as_deref(), linhas, &r.join(" "), copiar, tudo, &corte) };
        }
        "elementos" | "abas" | "acionar" | "aba" => {
            let mut r: Vec<String> = resto.to_vec();
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            let papel = tirar_opcao(&mut r, "--papel");
            let nome = r.join(" ");
            return match cmd.as_str() {
                "elementos" => {
                    let l = elementos::observar_janela(janela.as_deref(), Some(nome.as_str()).filter(|n| !n.is_empty()), 60)?;
                    let mut v = serde_json::to_value(&l)?;
                    if let Some(p) = &papel {
                        if let Some(a) = v["elementos"].as_array_mut() { a.retain(|e| e["papel"] == p.as_str()); }
                    }
                    Ok(v)
                }
                "abas" => contexto_abas::abas(janela.as_deref()),
                "aba" => contexto_abas::selecionar(janela.as_deref(), &nome),
                _ => {
                    anyhow::ensure!(!nome.is_empty(), "falta o nome do elemento");
                    acao::verificar_pausa()?;
                    // Botão que envia, publica ou compra: esse último passo não é do modelo.
                    envio::barrar_botao(&nome)?;
                    let e = elementos::acionar(janela.as_deref(), &nome, papel.as_deref())?;
                    Ok(serde_json::json!({ "ok": true, "acionado": e.nome, "papel": e.papel }))
                }
            };
        }
        "sessao" | "sessão" => {
            return match a(0).map(String::as_str) {
                Some("iniciar") => sessao::iniciar(resto.iter().any(|x| x == "--resposta")),
                Some("parar") if resto.iter().any(|x| x == "--enviar") => sessao::parar_enviando(),
                Some("parar") => sessao::parar(),
                Some("alternar") | None => sessao::alternar(),
                _ => bail!("use: op sessao iniciar | parar | alternar"),
            };
        }
        "tentaculo" | "tentáculo" => return tentaculo::comando(resto),
        "tentaculos" | "tentáculos" => return tentaculo::comando(&[]),
        "avisos" => return tentaculo::avisos(),
        "mesa" => return mesa::comando(resto),
        "anexar" => {
            // `op anexar --tela [--titulo T]`: captura a tela agora e anexa a captura.
            let mut r: Vec<String> = resto.to_vec();
            if tirar_flag(&mut r, "--tela") {
                ver(monitor.as_deref(), qualidade.max(85))?;
                r.insert(0, pasta_estado().join("tela.jpg").to_string_lossy().to_string());
            }
            return anexo::comando(&r);
        }
        "marcar" => {
            let mut r: Vec<String> = resto.to_vec();
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            let rf = referencia_atual(monitor.as_deref())?;
            return marcas::comando(&r, &rf.monitor, rf.largura, rf.altura, janela.as_deref());
        }
        "serve" => return serve::comando(resto),
        "hud" => return hud::comando(resto),
        "config" => return hud::comando_config(resto),
        "escuta" => {
            let mut r: Vec<String> = resto.to_vec();
            let enviar = tirar_opcao(&mut r, "--enviar").map(|m| m.parse()).transpose()?;
            return match r.first().map(String::as_str) {
                Some("iniciar") => escuta::iniciar(),
                Some("parar") => escuta::parar(enviar.or(hud::config()["enviar_ms"].as_u64())),
                _ => bail!("use: op escuta iniciar | op escuta parar [--enviar MS]"),
            };
        }
        "terminal" => {
            return match a(0).map(String::as_str) {
                Some("abrir") => escuta::abrir_terminal(&a(1).cloned().unwrap_or_else(escuta::pasta_sessao)),
                Some("alternar") | None => escuta::alternar_terminal(),
                Some("reiniciar") => escuta::reiniciar_terminal(),
                _ => bail!("use: op terminal abrir PASTA | op terminal alternar"),
            };
        }
        "ver" => return ver(monitor.as_deref(), qualidade),
        "assentar" => {
            let mut r: Vec<String> = resto.to_vec();
            let janela = tirar_opcao(&mut r, "--janela").map(|j| contexto_abas::resolver(&j)).transpose()?;
            let contem = tirar_opcao(&mut r, "--contem");
            let ate = tirar_opcao(&mut r, "--ate").and_then(|v| v.parse().ok()).unwrap_or(4000);
            return texto::assentar(janela.as_deref(), contem.as_deref(), ate);
        }
        "janelas" => return janelas(monitor.as_deref()),
        "apps" => {
            let lista = apps::todos();
            let q = resto.join(" ");
            let v: Vec<_> = lista
                .iter()
                .filter(|x| q.is_empty() || apps::normalizar(&x.nome).contains(&apps::normalizar(&q)))
                .map(|x| json!({ "nome": x.nome, "id": x.id, "generico": x.generico }))
                .collect();
            return Ok(json!(v));
        }
        // Tecla 9: fecha ou reabre o microfone da conversa contínua, sem pausar o Otto.
        "apelido" => return gancho::aprender_apelido(a(0).map(String::as_str).unwrap_or(""), &resto.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")),
        "apelidos" => return Ok(json!({ "ok": true, "apelidos": gancho::apelidos() })),
        "som" => {
            match a(0).map(String::as_str) {
                Some("abaixar") => som::abaixar(),
                _ => som::voltar(),
            }
            return Ok(serde_json::json!({ "ok": true }));
        }
        "agentes" => return agentes::listar(),
        "agente" => return agentes::focar(&resto.join(" ")),
        "agente-enviar" => return agentes::enviar(&resto.join(" ")),
        "agente-limpar" => return agentes::limpar(&resto.join(" ")),
        "agente-qual" => return agentes::qual(&resto.join(" ")),
        "baixar" => return baixar::baixar(resto),
        "gravar" => return gravar::gravar(resto),
        "agente-novo" => return agentes::novo(resto),
        "agente-esperar" => return agentes::esperar(resto),
        "secao" | "seção" => return agentes::secao(&resto.join(" ")),
        "escrever-mao" | "escrever-mão" => return letra::escrever(&referencia_atual(monitor.as_deref())?, resto),
        "referencia" | "referência" => return referencia::buscar(resto),
        "desenhar-imagem" => return esboco::desenhar(&referencia_atual(monitor.as_deref())?, resto),
        "desenhar" => return letra::desenhar(&referencia_atual(monitor.as_deref())?, resto),
        "pesquisar" => return receitas::pesquisar(resto),
        // `op site ENDEREÇO`: vai para a aba que já tem o site ou abre numa aba nova, sem digitar.
        "site" => {
            let e = a(0).context("use: op site ENDEREÇO (ex.: op site github.com)")?;
            let url = if e.contains("://") { e.clone() } else { format!("https://{e}") };
            return contexto_abas::abrir_site(&url);
        }
        "mensagem" => return receitas::mensagem(resto),
        "fim" => return receitas::fim(resto),
        "mudo" => {
            return sessao::mudo(match a(0).map(String::as_str) { Some("ligar") => Some(true), Some("desligar") => Some(false), _ => None });
        }
        "pausar" => {
            std::fs::create_dir_all(pasta_estado())?;
            let motivo = if resto.is_empty() { "pedido do usuário".into() } else { resto.join(" ") };
            std::fs::write(pasta_estado().join("pausa"), &motivo)?;
            motor::interromper();
            hud::mostrar("pausado", "", &motivo);
            return Ok(json!({ "ok": true, "pausado": motivo }));
        }
        "retomar" => {
            let _ = std::fs::remove_file(pasta_estado().join("pausa"));
            hud::mostrar("livre", "", "");
            return Ok(json!({ "ok": true, "retomado": true }));
        }
        "arrastar" => vec![Acao::Arrastar { de: [num(a(0), "X1")?, num(a(1), "Y1")?], para: [num(a(2), "X2")?, num(a(3), "Y2")?] }],
        "clicar" => {
            let botao = if resto.iter().any(|s| s == "direito") {
                Some(Botao::Direito)
            } else if resto.iter().any(|s| s == "meio") {
                Some(Botao::Meio)
            } else {
                None
            };
            let vezes = if resto.iter().any(|s| s == "duplo") { 2 } else { 1 };
            vec![Acao::Clicar { x: num(a(0), "X")?, y: num(a(1), "Y")?, botao, vezes }]
        }
        "apontar" => vec![Acao::Apontar { x: num(a(0), "X")?, y: num(a(1), "Y")? }],
        "digitar" => {
            if resto.is_empty() {
                bail!("falta o texto");
            }
            let mut r: Vec<String> = resto.to_vec();
            if let Some(agente) = tirar_opcao(&mut r, "--agente") {
                if seco {
                    return agentes::qual(&agente);
                }
                return agentes::escrever(&agente, &r.join(" "));
            }
            vec![Acao::Digitar(resto.join(" "))]
        }
        "tecla" => vec![Acao::Tecla(a(0).context("falta o atalho")?.clone())],
        "tecla-em" => vec![Acao::TeclaEm {
            atalho: a(0).context("falta o atalho")?.clone(),
            janela: a(1).context("falta a janela")?.clone(),
        }],
        "rolar" => {
            let direcao = match a(0).map(String::as_str) {
                Some("baixo") | None => Direcao::Baixo,
                Some("cima") => Direcao::Cima,
                Some("esquerda") => Direcao::Esquerda,
                Some("direita") => Direcao::Direita,
                Some(o) => bail!("direção desconhecida: {o}"),
            };
            let vezes = a(1).map(|n| n.parse()).transpose()?.unwrap_or(3);
            vec![Acao::Rolar { direcao, vezes }]
        }
        "esperar" => vec![Acao::Esperar(num(a(0), "MS")?)],
        "area" | "área" => vec![Acao::Area(num(a(0), "N")?)],
        "mover" => vec![Acao::MoverParaArea(num(a(0), "N")?)],
        "focar" => vec![Acao::Focar(resto.join(" "))],
        "fechar" => vec![Acao::Fechar],
        "cheia" => vec![Acao::TelaCheia],
        "flutuar" => vec![Acao::Flutuar],
        "abrir" => vec![Acao::Abrir(resto.join(" "))],
        "lote" => {
            let texto = match a(0).map(String::as_str) {
                None | Some("-") => {
                    let mut s = String::new();
                    std::io::stdin().read_to_string(&mut s)?;
                    s
                }
                Some(_) => resto.join(" "),
            };
            serde_json::from_str(&texto).context("lote: JSON inválido (esperado uma lista de ações)")?
        }
        "_devolver-area" => {
            acao::devolver_area(resto.first().map(String::as_str).unwrap_or(""))?;
            return Ok(json!({ "ok": true }));
        }
        // Diagnóstico da trava do Enter: onde o navegador diz que o foco está.
        "_foco" => {
            let j = match resto.first() {
                Some(e) => e.clone(),
                None => hypr::janela_ativa()?.context("nenhuma janela em foco")?.address,
            };
            return Ok(match elementos::campo_focado(Some(&j))? {
                elementos::Foco::Moldura => json!({ "ok": true, "foco": "moldura" }),
                elementos::Foco::Campo(n, t, m) => json!({ "ok": true, "foco": "campo", "nome": n, "caracteres": t.chars().count(), "varias_linhas": m }),
                elementos::Foco::Fora { rascunho } => json!({ "ok": true, "foco": "fora", "rascunho": rascunho }),
            });
        }
        outro => bail!("comando desconhecido: {outro} (veja `op ajuda`)"),
    };

    let mut ctx = Contexto { referencia: referencia_atual(monitor.as_deref())?, seco, apps: None, alvo: None, declarado: false };
    let t = Instant::now();
    let passos = acao::executar_lote(&acoes, &mut ctx)?;
    let ok = passos.iter().all(|p| p.ok) && passos.len() == acoes.len();
    Ok(json!({
        "ok": ok,
        "seco": seco,
        "monitor": ctx.referencia.monitor,
        "passos": passos,
        "total_ms": t.elapsed().as_millis(),
    }))
}

fn janelas(monitor: Option<&str>) -> Result<serde_json::Value> {
    let r = referencia(monitor)?;
    let ativa = hypr::janela_ativa()?.map(|j| j.address);
    let mut js = hypr::janelas()?;
    js.sort_by_key(|j| j.foco);
    let v: Vec<_> = js
        .iter()
        .filter(|j| j.mapped && !j.hidden)
        .map(|j| {
            let (x, y) = (j.at[0] - r.x, j.at[1] - r.y);
            let visivel = x + j.size[0] > 0 && y + j.size[1] > 0 && x < r.largura && y < r.altura;
            json!({
                "endereco": j.address,
                "classe": j.class,
                "titulo": j.title,
                "area": j.workspace.name,
                "x": x, "y": y, "largura": j.size[0], "altura": j.size[1],
                "visivel_no_monitor": visivel,
                "ativa": Some(&j.address) == ativa.as_ref(),
                "flutuante": j.floating,
            })
        })
        .collect();
    Ok(json!({ "monitor": r.monitor, "largura": r.largura, "altura": r.altura, "janelas": v }))
}

fn ver(monitor: Option<&str>, qualidade: u8) -> Result<serde_json::Value> {
    let t = Instant::now();
    let r = referencia(monitor)?;
    let pasta = pasta_estado();
    std::fs::create_dir_all(&pasta)?;
    let imagem = pasta.join("tela.jpg");
    marcas::limpar_para_captura();
    // Com prazo: numa mesa que parou de desenhar a captura ficava presa por minutos (22/12/2026).
    let st = Command::new("timeout")
        .args(["-k", "1", "6", "grim", "-o", &r.monitor, "-s", "1", "-t", "jpeg", "-q", &qualidade.to_string()])
        .arg(&imagem)
        .status()
        .context("não consegui rodar grim")?;
    if st.code() == Some(124) {
        bail!("a captura da tela não respondeu em 6 s (a tela parou de desenhar); tente de novo, e se repetir avise o usuário");
    }
    if !st.success() {
        bail!("grim falhou ao capturar {}", r.monitor);
    }
    std::fs::write(pasta.join("estado.json"), serde_json::to_string(&r)?)?;
    let mut v = janelas(Some(&r.monitor))?;
    let todas = v["janelas"].as_array().cloned().unwrap_or_default();
    v["janelas"] = json!(todas
        .into_iter()
        .filter(|j| j["visivel_no_monitor"] == true)
        .collect::<Vec<_>>());
    v["imagem"] = json!(imagem);
    v["ms"] = json!(t.elapsed().as_millis());
    v["coordenadas"] = json!("pixels desta imagem = coordenadas de op clicar");
    Ok(v)
}
