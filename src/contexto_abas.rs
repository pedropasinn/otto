//! Abas do navegador lidas pela acessibilidade: o que já está aberto vem antes de abrir
//! algo novo. "Abre o WhatsApp" com a aba do WhatsApp aberta deve ir para a aba.

use crate::{acao, elementos, hypr};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

const NAVEGADORES: [&str; 6] = ["brave", "chromium", "chrome", "firefox", "zen", "vivaldi"];

pub fn e_navegador(classe: &str) -> bool {
    let c = classe.to_lowercase();
    NAVEGADORES.iter().any(|n| c.contains(n))
}

/// Aceita endereço (0x…) ou nome/classe; devolve o endereço.
pub fn resolver(alvo: &str) -> Result<String> {
    if alvo.starts_with("0x") {
        return Ok(alvo.to_string());
    }
    let a = crate::apps::normalizar(alvo);
    hypr::janelas()?
        .into_iter()
        .find(|j| crate::apps::normalizar(&j.class).contains(&a) || crate::apps::normalizar(&j.title).contains(&a))
        .map(|j| j.address)
        .with_context(|| format!("não achei janela \"{alvo}\""))
}

/// A janela de navegador a usar: a pedida, a em foco se for navegador, ou a usada por último.
pub fn navegador(endereco: Option<&str>) -> Result<hypr::Janela> {
    let mut js = hypr::janelas()?;
    if let Some(e) = endereco {
        return js.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"));
    }
    js.retain(|j| e_navegador(&j.class) && j.mapped);
    js.sort_by_key(|j| if j.foco < 0 { i64::MAX } else { j.foco });
    js.into_iter().next().context("nenhum navegador aberto")
}

/// Nomes das abas, na ordem em que aparecem, com a selecionada marcada.
pub fn listar(endereco: Option<&str>) -> Result<(hypr::Janela, Vec<(String, bool)>)> {
    let j = navegador(endereco)?;
    // O título da janela muda sozinho (contadores, música); uma leitura que falhe é repetida.
    let l = elementos::observar_janela(Some(&j.address), None, 400)
        .or_else(|_| elementos::observar_janela(Some(&j.address), None, 400))?;
    // Só as abas do navegador: as mais rasas da árvore. Páginas também têm "abas" (filtros,
    // seções), que ficam mais fundo, dentro do conteúdo.
    let todas: Vec<_> = l.elementos.into_iter().filter(|e| e.papel == "aba").collect();
    let raso = todas.iter().map(|e| e.nivel).min().unwrap_or(0);
    let abas = todas.into_iter().filter(|e| e.nivel == raso).map(|e| (limpar(&e.nome), e.selecionado)).collect();
    Ok((j, abas))
}

/// O Brave acrescenta o uso de memória ao nome acessível da aba.
fn limpar(nome: &str) -> String {
    match nome.find(" - Memory usage - ") {
        Some(i) => nome[..i].to_string(),
        None => nome.to_string(),
    }
}

pub fn abas(endereco: Option<&str>) -> Result<Value> {
    let (j, abas) = listar(endereco)?;
    Ok(json!({
        "janela": j.address, "classe": j.class,
        "abas": abas.iter().enumerate().map(|(i, (n, s))| json!({ "n": i + 1, "nome": n, "ativa": s })).collect::<Vec<_>>(),
    }))
}

/// Acha a aba cujo nome contém `nome` (sem acento nem maiúsculas). Empate: erro com as opções.
pub fn procurar(abas: &[(String, bool)], nome: &str) -> Result<Option<usize>> {
    let alvo = crate::apps::normalizar(nome);
    if alvo.is_empty() {
        return Ok(None);
    }
    let achadas: Vec<usize> =
        abas.iter().enumerate().filter(|(_, (n, _))| crate::apps::normalizar(n).contains(&alvo)).map(|(i, _)| i).collect();
    // Sem o trecho exato, vale o título que tem todas as palavras ditas, em qualquer ordem.
    let achadas = if achadas.is_empty() {
        let palavras: Vec<&str> = alvo.split_whitespace().filter(|p| p.len() >= 3).collect();
        abas.iter().enumerate().filter(|(_, (n, _))| {
            let t = crate::apps::normalizar(n);
            !palavras.is_empty() && palavras.iter().all(|p| t.contains(p))
        }).map(|(i, _)| i).collect()
    } else {
        achadas
    };
    match achadas.len() {
        0 => Ok(None),
        1 => Ok(Some(achadas[0])),
        // Abas repetidas da mesma página: vai na que já está ativa, ou na primeira.
        _ if achadas.iter().all(|i| abas[*i].0 == abas[achadas[0]].0) => Ok(Some(achadas.iter().copied().find(|i| abas[*i].1).unwrap_or(achadas[0]))),
        _ => bail!(
            "há {} abas com \"{nome}\": {}",
            achadas.len(),
            achadas.iter().map(|i| abas[*i].0.as_str()).collect::<Vec<_>>().join(" | ")
        ),
    }
}

/// Vai para a aba pelo nome: foca o navegador e aciona a aba pela acessibilidade.
pub fn selecionar(endereco: Option<&str>, nome: &str) -> Result<Value> {
    acao::verificar_pausa()?;
    let (j, abas) = listar(endereco)?;
    // Na falha, a lista das abas já vai junto: dá para escolher a certa sem outro comando.
    let i = procurar(&abas, nome)?.with_context(|| {
        format!("nenhuma aba com \"{nome}\" no título. Abertas: {}", abas.iter().map(|(n, _)| n.chars().take(60).collect::<String>()).collect::<Vec<_>>().join(" | "))
    })?;
    hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address))))?;
    std::thread::sleep(std::time::Duration::from_millis(80));
    if !abas[i].1 {
        let antes = j.title.clone();
        elementos::acionar(Some(&j.address), &abas[i].0, Some("aba"))?;
        // Espera a aba aparecer (o título da janela muda), em vez de um tempo fixo.
        esperar_titulo(&j.address, &antes, 400);
    }
    Ok(json!({ "ok": true, "aba": abas[i].0, "n": i + 1, "janela": j.address }))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn abas() -> Vec<(String, bool)> {
        ["WhatsApp", "(3) Caixa de entrada - Gmail", "YouTube", "YouTube Music"].iter().map(|n| (n.to_string(), false)).collect()
    }

    #[test]
    fn tira_o_nome_do_site_do_endereco() {
        assert_eq!(nome_do_site("https://youtube.com/"), "youtube");
        assert_eq!(nome_do_site("https://web.whatsapp.com/"), "whatsapp");
        assert_eq!(nome_do_site("https://mail.google.com/mail"), "mail");
        assert_eq!(nome_do_site("https://www.github.com"), "github");
    }

    #[test]
    fn acha_aba_sem_acento_e_recusa_empate() {
        assert_eq!(procurar(&abas(), "whatsapp").unwrap(), Some(0));
        assert_eq!(procurar(&abas(), "GMAIL").unwrap(), Some(1));
        assert_eq!(procurar(&abas(), "spotify").unwrap(), None);
        assert!(procurar(&abas(), "youtube").is_err());
    }
}

/// Nome falado de um site a partir do endereço: "https://youtube.com/" → "youtube".
pub fn nome_do_site(url: &str) -> String {
    let host = url.split("://").last().unwrap_or(url).split('/').next().unwrap_or("");
    let host = host.strip_prefix("www.").unwrap_or(host);
    let partes: Vec<&str> = host.split('.').collect();
    // web.whatsapp.com → whatsapp; mail.google.com → google fica ruim, então usa o primeiro rótulo útil.
    match partes.as_slice() {
        [sub, dominio, ..] if matches!(*sub, "web" | "app" | "m" | "music") => dominio.to_string(),
        [sub, "google", ..] => sub.to_string(),
        [dominio, ..] => dominio.to_string(),
        [] => String::new(),
    }
}

fn esperar_titulo(endereco: &str, antes: &str, ate_ms: u64) -> bool {
    let prazo = std::time::Instant::now() + std::time::Duration::from_millis(ate_ms);
    while std::time::Instant::now() < prazo {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if hypr::janelas().ok().and_then(|js| js.into_iter().find(|x| x.address == endereco)).is_some_and(|x| x.title != antes) {
            return true;
        }
    }
    false
}

/// Abre o endereço numa aba nova da instância do navegador a que a janela pertence: roda o
/// mesmo executável (e o mesmo perfil), que entrega o endereço à instância aberta e sai.
pub fn abrir_url(j: &hypr::Janela, url: &str) -> Result<()> {
    anyhow::ensure!(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://"), "endereço sem http(s)");
    anyhow::ensure!(j.pid > 0, "janela sem processo");
    let exe = std::fs::read_link(format!("/proc/{}/exe", j.pid)).context("não achei o executável do navegador")?;
    let linha = std::fs::read(format!("/proc/{}/cmdline", j.pid)).unwrap_or_default();
    let perfil: Vec<String> = linha
        // O Chromium reescreve a própria linha de comando como um texto só, com espaços.
        .split(|b| *b == 0 || *b == b' ')
        .map(|a| String::from_utf8_lossy(a).to_string())
        .filter(|a| a.starts_with("--user-data-dir=") || a.starts_with("--profile-directory=") || a.starts_with("--ozone-platform"))
        .collect();
    // Só quando a instância do navegador usa a mesma pasta de configuração que eu: senão o
    // comando abriria OUTRO navegador, com outro perfil.
    let ambiente = std::fs::read(format!("/proc/{}/environ", j.pid)).unwrap_or_default();
    let dele = ambiente.split(|b| *b == 0).find_map(|v| std::str::from_utf8(v).ok()?.strip_prefix("XDG_CONFIG_HOME=").map(str::to_string));
    // Sem a variável, vale o padrão (~/.config): o navegador costuma não tê-la e eu tenho.
    let padrao = format!("{}/.config", std::env::var("HOME").unwrap_or_default());
    let dele = Some(dele.unwrap_or_else(|| padrao.clone()));
    let meu = Some(std::env::var("XDG_CONFIG_HOME").unwrap_or(padrao));
    anyhow::ensure!(perfil.iter().any(|a| a.starts_with("--user-data-dir=")) || dele == meu, "o navegador usa outra pasta de configuração");
    let antes = j.title.clone();
    std::process::Command::new("setsid")
        .arg("-f")
        .arg(exe)
        .args(&perfil)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("não consegui chamar o navegador")?;
    // A aba nova muda o título da janela; se nada mudar, quem chamou usa o caminho antigo.
    anyhow::ensure!(esperar_titulo(&j.address, &antes, 2500), "a aba nova não apareceu");
    Ok(())
}

/// "Abre SITE": vai para a aba que já tem o site; senão abre numa aba NOVA do navegador
/// (nunca por cima da aba atual).
pub fn abrir_site(url: &str) -> Result<Value> {
    acao::verificar_pausa()?;
    let nome = nome_do_site(url);
    let (j, abas) = listar(None)?;
    if let Some(i) = procurar(&abas, &nome)? {
        hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address))))?;
        elementos::acionar(Some(&j.address), &abas[i].0, Some("aba"))?;
        return Ok(json!({ "ok": true, "aba": abas[i].0 }));
    }
    hypr::despachar(&format!("hl.dsp.focus({{ window = {} }})", hypr::lua_str(&format!("address:{}", j.address))))?;
    // Pela linha de comando do próprio navegador: abre a aba sem digitar nada (digitando, um
    // foco que não chegou mandava o endereço para outra janela) e sem esperas fixas.
    if abrir_url(&j, url).is_ok() {
        return Ok(json!({ "ok": true, "nova_aba": url }));
    }
    let chegou = (0..15).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        hypr::janela_ativa().ok().flatten().is_some_and(|a| a.address == j.address)
    });
    anyhow::ensure!(chegou, "não consegui pôr o navegador em foco; não digitei o endereço");
    let wtype = |args: &[&str]| -> Result<()> {
        let st = std::process::Command::new("wtype").args(args).status()?;
        anyhow::ensure!(st.success(), "wtype falhou");
        Ok(())
    };
    wtype(&["-M", "ctrl", "-k", "t", "-m", "ctrl"])?;
    std::thread::sleep(std::time::Duration::from_millis(200));
    wtype(&["--", url])?;
    wtype(&["-k", "Return"])?;
    Ok(json!({ "ok": true, "nova_aba": url }))
}
