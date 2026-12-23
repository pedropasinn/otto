//! Estado mostrado no indicador da barra (plugin pedro.operador do shell do Omarchy)
//! e as preferências que a tela de configuração dele altera.
//!
//! O indicador só lê `~/.cache/operador/hud.json`; quem escreve é sempre o `op`.

use crate::acao::pasta_estado;
use crate::escuta::agora_ms;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;

/// Estados: ouvindo, entendendo, feito, falhou, pergunta, pensando, agindo, pronto, pausado, livre.
pub fn mostrar(estado: &str, frase: &str, texto: &str) {
    // Com uma prévia de envio esperando o sim ou não, a pergunta fica na tela: resposta final
    // do modelo, comando em andamento e estados da escuta não passam por cima dela.
    if matches!(estado, "pronto" | "agindo" | "sessao" | "ouvindo" | "entendendo") {
        if let Some(p) = crate::envio::pendente() {
            return pergunta_da_previa(&p.para, &p.texto, estado);
        }
    }
    gravar(estado, frase, texto, "");
}

/// A pergunta "Enviar para X?" com o rascunho. `escuta`: "" (microfone fechado), "sessao"
/// (aberto, esperando), "ouvindo" (ele está falando) ou "entendendo".
pub fn pergunta_da_previa(para: &str, rascunho: &str, escuta: &str) {
    let escuta = if matches!(escuta, "sessao" | "ouvindo" | "entendendo") { escuta } else { "" };
    gravar("pergunta", &format!("Enviar para {para}?"), rascunho, escuta);
}

fn gravar(estado: &str, frase: &str, texto: &str, escuta: &str) {
    let _ = std::fs::create_dir_all(pasta_estado());
    let corte = |s: &str| s.chars().take(240).collect::<String>();
    let mut v = json!({ "estado": estado, "frase": corte(frase), "texto": resumir(texto, 240), "quando_ms": agora_ms() as u64 });
    // Resposta do modelo ou prévia de envio: vai inteira, em partes que cabem na janelinha.
    if matches!(estado, "pronto" | "pergunta") && texto.chars().count() > 200 {
        let (partes, pergunta) = em_partes(texto);
        v["partes"] = json!(partes);
        v["pergunta"] = json!(pergunta);
    }
    if !escuta.is_empty() {
        v["escuta"] = json!(escuta);
    }
    let _ = std::fs::write(pasta_estado().join("hud.json"), v.to_string());
    // O plugin vigia este arquivo; precisa existir antes da primeira tecla de página.
    let pagina = pasta_estado().join("hud-pagina.json");
    if !pagina.exists() {
        let _ = std::fs::write(pagina, "{}");
    }
}

const COLUNAS: usize = 44;
const LINHAS: usize = 6;

fn linhas_de(texto: &str) -> usize {
    texto.split('\n').map(|l| l.chars().count().div_ceil(COLUNAS).max(1)).sum()
}

/// Divide a resposta em partes de até seis linhas, quebrando em fim de frase e mantendo as
/// quebras de linha. Se termina numa pergunta, ela sai à parte: fica fixa no rodapé.
pub fn em_partes(texto: &str) -> (Vec<String>, String) {
    let limpo: String = texto.replace("**", "").replace('`', "").replace("\r", "");
    let mut paragrafos: Vec<String> = limpo
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>']).trim().split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    let mut pergunta = String::new();
    if let Some(ultimo) = paragrafos.last_mut() {
        if ultimo.ends_with('?') {
            let corpo = &ultimo[..ultimo.len() - 1];
            let inicio = corpo.rfind(['.', '!', '?', ':']).map(|i| i + 1).unwrap_or(0);
            let p = ultimo[inicio..].trim().to_string();
            if p.chars().count() <= 160 {
                pergunta = p;
                *ultimo = ultimo[..inicio].trim().to_string();
            }
        }
    }
    paragrafos.retain(|p| !p.is_empty());
    // Pedaços que não se dividem: frases. Cada um lembra se abre parágrafo.
    let mut pedacos: Vec<(String, bool)> = Vec::new();
    for par in &paragrafos {
        let mut atual = String::new();
        let mut primeiro = true;
        let letras: Vec<char> = par.chars().collect();
        for (i, c) in letras.iter().enumerate() {
            atual.push(*c);
            let fim_de_frase = matches!(c, '.' | '!' | '?' | ';') && letras.get(i + 1).is_none_or(|n| *n == ' ');
            if fim_de_frase || atual.chars().count() >= COLUNAS * LINHAS {
                pedacos.push((atual.trim().to_string(), primeiro));
                primeiro = false;
                atual.clear();
            }
        }
        if !atual.trim().is_empty() {
            pedacos.push((atual.trim().to_string(), primeiro));
        }
    }
    let mut partes: Vec<String> = Vec::new();
    let mut atual = String::new();
    for (p, abre) in pedacos {
        let junto = if atual.is_empty() { p.clone() } else if abre { format!("{atual}\n{p}") } else { format!("{atual} {p}") };
        if !atual.is_empty() && linhas_de(&junto) > LINHAS {
            partes.push(std::mem::take(&mut atual));
            atual = p;
        } else {
            atual = junto;
        }
    }
    if !atual.is_empty() {
        partes.push(atual);
    }
    partes.truncate(12);
    (partes, pergunta)
}

/// `op hud pagina proxima|anterior`: as teclas 6 e 4 passam as partes da resposta na janelinha.
fn pagina(direcao: &str) -> Result<Value> {
    let delta = match direcao {
        "proxima" | "próxima" => 1,
        "anterior" => -1,
        _ => bail!("use: op hud pagina proxima | anterior"),
    };
    std::fs::write(pasta_estado().join("hud-pagina.json"), json!({ "delta": delta, "quando_ms": agora_ms() as u64 }).to_string())?;
    Ok(json!({ "ok": true }))
}

/// Cabe o texto no aviso sem perder a pergunta final: se a resposta termina perguntando,
/// a pergunta fica inteira e o começo é que encurta.
pub fn resumir(texto: &str, limite: usize) -> String {
    let t = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= limite {
        return t;
    }
    if t.ends_with('?') {
        let corpo = &t[..t.len() - 1];
        let inicio = corpo.rfind(['.', '!', '?', ':']).map(|i| i + 1).unwrap_or(0);
        let pergunta = t[inicio..].trim();
        let n = pergunta.chars().count();
        if n > 0 && n + 12 < limite {
            let cabeca: String = t.chars().take(limite - n - 3).collect();
            return format!("{}… {}", cabeca.trim_end(), pergunta);
        }
    }
    let mut c: String = t.chars().take(limite - 1).collect();
    c.push('…');
    c
}

/// `op hud ESTADO [TEXTO]`: usado pelos hooks da sessão (ferramenta em uso, resposta pronta).
/// Se vier JSON de hook pelo stdin com a última resposta do modelo, ela vira o texto.
pub fn comando(args: &[String]) -> Result<Value> {
    let estado = args.first().map(String::as_str).unwrap_or("livre");
    if estado == "pagina" {
        return pagina(args.get(1).map(String::as_str).unwrap_or(""));
    }
    // Só lê o stdin quando chamado por um hook (`--hook`); senão ficaria preso esperando.
    let de_hook = args.get(1).map(String::as_str) == Some("--hook");
    let mut texto = if de_hook { String::new() } else { args.get(1).cloned().unwrap_or_default() };
    if de_hook {
        // O Claude só transcreve neste modo. Um Stop dele não é a resposta do Codex.
        if crate::motor::codex() {
            return Ok(json!({}));
        }
        crate::tempo::marcar("resposta", json!({ "estado": estado }));
        let mut entrada = String::new();
        let _ = std::io::stdin().read_to_string(&mut entrada);
        if let Ok(v) = serde_json::from_str::<Value>(&entrada) {
            if let Some(t) = v["last_assistant_message"].as_str() {
                texto = t.to_string();
            } else if let Some(t) = v["tool_input"]["command"].as_str() {
                texto = t.to_string();
            }
        }
    }
    publicar(estado, texto, de_hook);
    Ok(json!({}))
}

/// Partilhado pelo Stop do Claude e pelo cliente do Codex.
pub fn publicar(estado: &str, mut texto: String, abrir_microfone: bool) {
    if estado == "agindo" && !texto.is_empty() {
        crate::gancho::historico("otto", "(comando)", &texto);
        // Na barra aparece o que ele está fazendo, não o comando cru.
        texto = frase_do_comando(&texto);
    }
    if estado == "pronto" && !texto.is_empty() {
        crate::gancho::historico("otto", "(resposta)", &texto);
        // A resposta inteira, para o celular e para o aviso em partes.
        let inteira = json!({ "quando_ms": agora_ms() as u64, "texto": texto.chars().take(4000).collect::<String>() });
        let _ = std::fs::write(pasta_estado().join("ultima-resposta.json"), inteira.to_string());
        guardar_ultimo(&texto);
    }
    mostrar(estado, "", &texto);
    // O modelo terminou e deixou uma prévia esperando: abre o microfone para o sim ou não,
    // sem o usuário apertar nada. (Pedido vindo do celular não abre o microfone da mesa.)
    if estado == "pronto" && abrir_microfone && crate::envio::pendente().is_some() && !pasta_estado().join("pausa").exists() {
        let do_celular = std::fs::read_to_string(pasta_estado().join("celular.json")).is_ok_and(|t| t.contains("\"rodando\":true"));
        if !do_celular {
            crate::sessao::abrir_para_resposta();
        }
    }
}

/// Os cinco últimos pedidos com a resposta, para o cartão da barra: é onde o usuário confere
/// depois se algo que pediu foi feito.
fn guardar_ultimo(resposta: &str) {
    let ler = |n: &str| std::fs::read_to_string(pasta_estado().join(n)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let pedido = ler("ultima-fala.json").and_then(|v| v["frase"].as_str().map(str::to_string)).unwrap_or_default();
    let mut lista = ler("ultimos.json").and_then(|v| v.as_array().cloned()).unwrap_or_default();
    lista.insert(0, json!({
        "quando_ms": agora_ms() as u64,
        "pedido": pedido.chars().take(160).collect::<String>(),
        "resposta": resposta.chars().take(400).collect::<String>(),
    }));
    lista.truncate(5);
    let _ = std::fs::write(pasta_estado().join("ultimos.json"), Value::Array(lista).to_string());
}

/// Frase curta para o aviso, a partir do comando que o modelo mandou rodar. Tabela fixa:
/// não inventa etapa nem consulta modelo.
pub fn frase_do_comando(comando: &str) -> String {
    let palavras: Vec<&str> = comando.split_whitespace().collect();
    let i = palavras.iter().position(|p| *p == "op" || p.ends_with("/op"));
    let Some(i) = i else {
        return match palavras.first().copied() {
            Some("sleep") => "Esperando…".into(),
            _ => "Trabalhando…".into(),
        };
    };
    let sub = palavras.get(i + 1).copied().unwrap_or("");
    let resto: Vec<&str> = palavras[(i + 2).min(palavras.len())..]
        .iter()
        .copied()
        .take_while(|p| !matches!(*p, "|" | "&&" | ";" | "||"))
        .filter(|p| !p.starts_with("--") && !p.starts_with("0x"))
        .collect();
    let nome: String = resto.join(" ").trim_matches(['"', '\'']).chars().take(40).collect();
    let com = |base: &str| if nome.is_empty() { format!("{base}…") } else { format!("{base} {nome}…") };
    match sub {
        "ver" => "Olhando a tela…".into(),
        "janelas" => "Vendo as janelas…".into(),
        "texto" if palavras.contains(&"--copiar") => "Copiando o trecho…".into(),
        "texto" => "Lendo…".into(),
        "copiado" => "Conferindo o que copiei…".into(),
        "colar" => "Colando o texto…".into(),
        "digitar" => "Escrevendo…".into(),
        "tecla" | "tecla-em" => "Usando o teclado…".into(),
        "clicar" => "Clicando…".into(),
        "apontar" | "rolar" => "Rolando a página…".into(),
        "abas" => "Vendo as abas…".into(),
        "aba" => com("Indo para a aba"),
        "elementos" | "inspecionar-campos" => "Procurando na página…".into(),
        "acionar" => com("Acionando"),
        "abrir" => com("Abrindo"),
        "focar" => "Trocando de janela…".into(),
        "area" | "área" | "mover" => "Mudando de área…".into(),
        "esperar" => "Esperando…".into(),
        "lote" => "Executando os passos…".into(),
        "previa" | "prévia" => "Preparando a prévia do envio…".into(),
        "tentaculo" | "tentáculo" | "tentaculos" | "tentáculos" => "Falando com os tentáculos…".into(),
        "avisos" => "Vendo os avisos…".into(),
        _ => "Trabalhando…".into(),
    }
}

fn caminho_config() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    PathBuf::from(base).join("operador/config.json")
}

/// Preferências com os valores padrão preenchidos.
pub fn config() -> Value {
    let mut c = json!({ "motor": "claude", "modelo_codex": "gpt-6-luna", "esforco_codex": "low", "enviar_ms": 450, "silencio_ms": 900, "confirmar_fechar": true, "modelo": "claude-opus-5-6", "esforco": "low" });
    if let Ok(Value::Object(lido)) =
        std::fs::read_to_string(caminho_config()).map_err(|_| ()).and_then(|t| serde_json::from_str(&t).map_err(|_| ()))
    {
        for (k, v) in lido {
            c[k] = v;
        }
    }
    c
}

/// `op config` mostra; `op config CHAVE VALOR` altera.
pub fn comando_config(args: &[String]) -> Result<Value> {
    let mut c = config();
    if let (Some(chave), Some(valor)) = (args.first(), args.get(1)) {
        let novo: Value = match chave.as_str() {
            "enviar_ms" => {
                let n: u64 = valor.parse()?;
                if !(200..=3000).contains(&n) {
                    bail!("enviar_ms deve ficar entre 200 e 3000");
                }
                json!(n)
            }
            "silencio_ms" => {
                let n: u64 = valor.parse()?;
                if !(400..=3000).contains(&n) {
                    bail!("silencio_ms deve ficar entre 400 e 3000");
                }
                json!(n)
            }
            "motor" if matches!(valor.as_str(), "claude" | "codex") => json!(valor),
            "motor" => bail!("use: op motor claude|codex"),
            "modelo" | "modelo_codex" => {
                let ok = !valor.is_empty() && valor.chars().all(|c| c.is_ascii_alphanumeric() || "-.[]".contains(c));
                if !ok {
                    bail!("nome de modelo inválido: {valor}");
                }
                json!(valor)
            }
            "esforco" | "esforco_codex" => {
                if !["low", "medium", "high", "xhigh", "max"].contains(&valor.as_str()) {
                    bail!("esforço deve ser low, medium, high, xhigh ou max");
                }
                json!(valor)
            }
            "confirmar_fechar" => json!(matches!(valor.as_str(), "true" | "sim" | "1")),
            _ => bail!("preferência desconhecida: {chave}"),
        };
        c[chave.as_str()] = novo;
        let caminho = caminho_config();
        std::fs::create_dir_all(caminho.parent().unwrap())?;
        let novo = caminho.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&novo, serde_json::to_string_pretty(&c)?)?;
        std::fs::rename(novo, caminho)?;
        if chave == "motor" && valor == "claude" {
            crate::motor::encerrar();
        }
    }
    Ok(c)
}

#[cfg(test)]
mod testes {
    use super::resumir;

    #[test]
    fn resposta_longa_mantem_a_pergunta_final() {
        let longo = format!("{} Mando essa mensagem para o Victor?", "Deixei digitado um texto bem comprido. ".repeat(12));
        let r = resumir(&longo, 240);
        assert!(r.chars().count() <= 240);
        assert!(r.ends_with("Mando essa mensagem para o Victor?"));
        assert_eq!(resumir("curto", 240), "curto");
        assert!(resumir(&"a".repeat(500), 240).ends_with('…'));
    }

    #[test]
    fn resposta_longa_vira_partes() {
        let t = format!("{}\n\nSegundo parágrafo, curto.\n\nEnvio para o Rafael?", "Uma frase de tamanho médio para encher a janelinha. ".repeat(14));
        let (partes, pergunta) = super::em_partes(&t);
        assert_eq!(pergunta, "Envio para o Rafael?");
        assert!(partes.len() >= 3, "{}", partes.len());
        assert!(partes.iter().all(|p| super::linhas_de(p) <= 6), "{partes:?}");
        assert!(partes.iter().all(|p| p.ends_with('.')));
        assert!(partes.last().unwrap().contains("Segundo parágrafo"));
        let (uma, sem) = super::em_partes("**Pronto**, abri o `WhatsApp`.");
        assert_eq!(uma, vec!["Pronto, abri o WhatsApp."]);
        assert_eq!(sem, "");
    }

    #[test]
    fn comando_vira_frase() {
        use super::frase_do_comando as f;
        assert_eq!(f("op texto --janela 0x55aa | head -c 300"), "Lendo…");
        assert_eq!(f("op texto --copiar \"começo ... fim\""), "Copiando o trecho…");
        assert_eq!(f("/home/eu/.local/bin/op aba WhatsApp"), "Indo para a aba WhatsApp…");
        assert_eq!(f("op abrir brave && op ver"), "Abrindo brave…");
        assert_eq!(f("sleep 2"), "Esperando…");
        assert_eq!(f("python3 -c 'x'"), "Trabalhando…");
    }
}
