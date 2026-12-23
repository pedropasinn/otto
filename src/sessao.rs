//! Modo sessão: liga uma vez e fica ouvindo, sem segurar tecla.
//!
//! O Claude Code continua fazendo a transcrição. Aqui só se decide QUANDO: um detector de
//! fala por energia ouve o microfone (pw-record) e, quando a fala é seguida de silêncio,
//! solta o "Espaço segurado", manda Enter e volta a segurar para a frase seguinte.
//! Medido em 21/12/2026: Enter com a tecla ainda segurada envia a primeira frase, mas a
//! seguinte se acumula na caixa; por isso cada frase é um ciclo soltar → enviar → segurar.

use crate::acao::pasta_estado;
use crate::escuta::{self, agora_ms};
use crate::hypr;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TAXA: usize = 16_000;
const QUADRO: usize = TAXA / 50; // 20 ms
/// Fala começa depois deste tempo acima do limiar.
const INICIO_MS: u64 = 60;
/// Som acima do limiar por menos que isto, dentro de uma "frase", é ruído e não fala.
const FALA_MINIMA_MS: u64 = 240;
/// Sem fala por este tempo, a sessão se desliga sozinha.
/// Silêncio a mais para frase que parou em palavra de ligação ou vírgula.
const EXTRA_ABERTA_MS: u64 = 700;

/// Silêncio a mais conforme o tempo já falado: até 2,5 s nada (comandos curtos seguem
/// rápidos), até 5 s mais 0,4 s, daí em diante mais 0,7 s.
pub fn extra_por_duracao(dita_ms: u64) -> u64 {
    match dita_ms {
        0..2500 => 0,
        2500..5000 => 400,
        _ => 700,
    }
}

/// Quanto silêncio encerra uma fala que já durou `dita_ms`.
pub fn limite_de_silencio(silencio_ms: u64, dita_ms: u64, aberta: bool) -> u64 {
    let por_duracao = silencio_ms + extra_por_duracao(dita_ms);
    if aberta { por_duracao.max(silencio_ms + EXTRA_ABERTA_MS) } else { por_duracao }
}

/// O que o ditado já escreveu na caixa do Otto (o texto depois do último "❯").
fn texto_da_caixa() -> String {
    let o = Command::new("tmux").args(["-L", "otto", "capture-pane", "-p", "-t", "otto"]).output();
    let tela = o.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let linhas: Vec<&str> = tela.lines().collect();
    let Some(i) = linhas.iter().rposition(|l| l.trim_start().starts_with('❯')) else { return String::new() };
    linhas[i..].iter().take_while(|l| !l.trim_start().starts_with('─')).map(|l| l.trim_start_matches('❯').trim()).collect::<Vec<_>>().join(" ")
}

/// A frase parou no meio? Termina em vírgula ou numa palavra que pede continuação.
pub fn frase_em_aberto(texto: &str) -> bool {
    let t = texto.trim().trim_end_matches(['█', '▁', ' ']);
    if t.is_empty() || t.ends_with(['.', '?', '!']) {
        return false;
    }
    if t.ends_with([',', ':', ';', '…']) {
        return true;
    }
    let n = crate::apps::normalizar(t).to_lowercase();
    let ultima = n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).next_back().unwrap_or("");
    const ABERTAS: [&str; 52] = [
        "que", "e", "para", "pra", "pro", "aquele", "aquela", "aquilo", "o", "a", "os", "as", "de", "do", "da", "dos", "das", "no", "na", "nos", "nas",
        "em", "com", "um", "uma", "mas", "porque", "se", "ou", "tipo", "por", "como", "quando", "onde", "esse", "essa", "este", "esta", "ao", "meu", "minha",
        "seu", "sua", "nesse", "nessa", "naquele", "naquela", "eu", "voce", "ele", "ela", "ate",
    ];
    ABERTAS.contains(&ultima)
}

const OCIOSA: Duration = Duration::from_secs(600);
/// Com a tecla "segurada" e sem fala, renova a escuta de tempos em tempos.
const RENOVAR: Duration = Duration::from_secs(45);

fn pidfile() -> std::path::PathBuf {
    pasta_estado().join("sessao.pid")
}

pub fn ativa() -> bool {
    std::fs::read_to_string(pidfile())
        .ok()
        .and_then(|p| p.trim().parse::<u32>().ok())
        .is_some_and(|p| std::path::Path::new(&format!("/proc/{p}")).exists())
}

/// Marca deixada por `op sessao parar --enviar`: ao encerrar, a frase em andamento é
/// enviada em vez de descartada (tecla segurada: soltar também envia).
fn marca_enviar() -> std::path::PathBuf {
    pasta_estado().join("sessao.enviar")
}

pub fn parar_enviando() -> Result<Value> {
    if ativa() {
        let _ = std::fs::write(marca_enviar(), "");
    }
    parar()
}

pub fn parar() -> Result<Value> {
    let havia = ativa();
    let _ = std::fs::remove_file(pidfile());
    crate::som::voltar();
    Ok(json!({ "ok": true, "parou": havia }))
}

fn arquivo_mudo() -> std::path::PathBuf {
    pasta_estado().join("mudo")
}

/// Tecla 9: fecha ou reabre o microfone da conversa contínua. Não pausa o Otto: o que
/// ele estiver fazendo continua.
pub fn mudo(quer: Option<bool>) -> Result<Value> {
    if !ativa() {
        let _ = std::fs::remove_file(arquivo_mudo());
        crate::hud::mostrar("feito", "A escuta não está ligada", "");
        return Ok(json!({ "ok": true, "mudo": false, "conversa": false }));
    }
    let ligar = quer.unwrap_or(!arquivo_mudo().exists());
    if ligar {
        std::fs::write(arquivo_mudo(), "")?;
    } else {
        let _ = std::fs::remove_file(arquivo_mudo());
    }
    Ok(json!({ "ok": true, "mudo": ligar, "conversa": true }))
}

pub fn alternar() -> Result<Value> {
    // Desligar a escuta também interrompe o que o Otto estiver fazendo (Esc na sessão dele).
    if ativa() {
        crate::motor::interromper();
        let r = parar();
        if let Ok(j) = escuta::janela_operador() {
            let _ = escuta::mandar_tecla("", "Escape", &j);
        }
        r
    } else {
        iniciar(false)
    }
}

/// Segura o Espaço no terminal do operador até `solto` virar verdadeiro.
fn segurar(operador: String, solto: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !solto.load(Ordering::Relaxed) {
            if escuta::mandar_tecla("", "space", &operador).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    })
}

fn marcar_alvo() {
    if let Ok(ativa) = hypr::janela_ativa() {
        let inv = escuta::Invocacao {
            id: format!("i{}", agora_ms()),
            quando_ms: agora_ms(),
            janela: ativa.as_ref().map(|j| j.address.clone()),
            classe: ativa.as_ref().map(|j| j.class.clone()),
            area: ativa.as_ref().map(|j| j.workspace.name.clone()),
        };
        if let Ok(t) = serde_json::to_string(&inv) {
            let _ = std::fs::write(pasta_estado().join("invocacao.json"), t);
        }
    }
}

/// Abre, solta, o microfone para o sim ou não de uma prévia de envio.
pub fn abrir_para_resposta() {
    if ativa() {
        return;
    }
    let Ok(eu) = std::env::current_exe() else { return };
    let _ = Command::new("setsid")
        .arg("-f")
        .arg(eu)
        .args(["sessao", "iniciar", "--resposta"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Quanto o microfone espera pelo sim ou não depois de uma prévia de envio.
const ESPERA_RESPOSTA: Duration = Duration::from_secs(30);

/// `resposta`: aberta sozinha depois de uma prévia de envio. Ouve uma frase só (o sim ou
/// não), envia e fecha; sem fala em 30 s, fecha e a pergunta continua valendo.
pub fn iniciar(resposta: bool) -> Result<Value> {
    if resposta {
        // O Claude Code acabou de terminar a resposta; dá tempo de a caixa de texto voltar.
        std::thread::sleep(Duration::from_millis(500));
        if crate::envio::pendente().is_none() {
            return Ok(json!({ "ok": true, "sem_previa": true }));
        }
    }
    if ativa() {
        return Ok(json!({ "ok": true, "ja_ativa": true }));
    }
    let operador = escuta::janela_operador().context("abra o operador antes (tecla 0 ou segure o 8 uma vez)")?;
    if !resposta {
        // A conversa sempre começa com o microfone aberto.
        let _ = std::fs::remove_file(arquivo_mudo());
    }
    std::fs::create_dir_all(pasta_estado())?;
    let eu = std::process::id().to_string();
    std::fs::write(pidfile(), &eu)?;
    let _ = std::fs::remove_file(marca_enviar());
    let cfg = crate::hud::config();
    let silencio_ms = cfg["silencio_ms"].as_u64().unwrap_or(900);
    let enviar_ms = cfg["enviar_ms"].as_u64().unwrap_or(450);
    let soltar_ms = std::env::var("OP_SOLTAR_MS").ok().and_then(|v| v.parse().ok()).or(cfg["soltar_ms"].as_u64()).unwrap_or(750);

    let mut args = vec!["--raw", "--rate", "16000", "--channels", "1", "--format", "s16", "--latency", "20ms"];
    let alvo = std::env::var("OP_MIC").ok();
    if let Some(a) = &alvo {
        args.extend(["--target", a.as_str()]);
    }
    args.push("-");
    let mut mic = Command::new("pw-record")
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("não consegui abrir o microfone (pw-record)")?;
    let mut saida = mic.stdout.take().context("sem áudio do microfone")?;

    crate::hud::mostrar("sessao", "", "");
    // O ícone da barra fica aceso enquanto a conversa contínua está ligada.
    let marcar = |ligada: bool, mudo: bool| {
        if !resposta {
            let _ = std::fs::write(pasta_estado().join("conversa.json"), json!({ "ligada": ligada, "mudo": mudo, "quando_ms": escuta::agora_ms() as u64 }).to_string());
        }
    };
    let marcar_conversa = |ligada: bool| marcar(ligada, false);
    let mut no_mudo = false;
    marcar_conversa(true);
    let _ = escuta::mandar_tecla("CTRL", "u", &operador);
    let mut solto = Arc::new(AtomicBool::new(false));
    let mut mao = Some(segurar(operador.clone(), solto.clone()));
    let mut segurando_desde = Instant::now();

    let mut piso: f64 = 200.0; // ruído de fundo estimado
    let mut acima_ms = 0u64;
    let mut abaixo_ms = 0u64;
    let mut falando = false;
    let mut houve_fala = false;
    let mut ultima_fala = Instant::now();
    let mut frases = 0u32;
    let mut segurar_em: Option<Instant> = None;
    let mut limpar_ruido = false;
    let mut enviar_em: Option<Instant> = None;
    let mut bruto = vec![0u8; QUADRO * 2];
    let dono = |eu: &str| std::fs::read_to_string(pidfile()).is_ok_and(|p| p.trim() == eu);

    let aberta = Instant::now();
    let mut fechar_em: Option<Instant> = None;
    let mut fala_ms = 0u64;
    // Fim de fala adaptável: quando a fala começou e se a caixa mostrou frase em aberto.
    let mut fala_desde = Instant::now();
    let mut em_aberto: Option<bool> = None;
    let adaptavel = cfg["silencio_adaptavel"].as_bool().unwrap_or(true);
    let mut avisou = false;
    while dono(&eu) && ultima_fala.elapsed() < OCIOSA {
        if resposta {
            if frases == 0 && !falando && aberta.elapsed() > ESPERA_RESPOSTA {
                break;
            }
            if fechar_em.is_some_and(|t| Instant::now() >= t) {
                break;
            }
        }
        if saida.read_exact(&mut bruto).is_err() {
            break;
        }
        // Mudo (tecla 9): larga a tecla de falar e ignora o microfone até reabrir.
        if !resposta && arquivo_mudo().exists() {
            if !no_mudo {
                no_mudo = true;
                solto.store(true, Ordering::Relaxed);
                if let Some(m) = mao.take() {
                    let _ = m.join();
                }
                std::thread::sleep(Duration::from_millis(300));
                let _ = escuta::mandar_tecla("CTRL", "u", &operador);
                falando = false;
                houve_fala = false;
                fala_ms = 0;
                acima_ms = 0;
                segurar_em = None;
                enviar_em = None;
                marcar(true, true);
                crate::hud::mostrar("feito", "Microfone fechado", "");
            }
            ultima_fala = Instant::now();
            continue;
        } else if no_mudo {
            no_mudo = false;
            let _ = escuta::mandar_tecla("CTRL", "u", &operador);
            solto = Arc::new(AtomicBool::new(false));
            mao = Some(segurar(operador.clone(), solto.clone()));
            segurando_desde = Instant::now();
            ultima_fala = Instant::now();
            marcar(true, false);
            crate::hud::mostrar("sessao", "", "");
        }
        let soma: f64 = bruto.chunks_exact(2).map(|b| (i16::from_le_bytes([b[0], b[1]]) as f64).powi(2)).sum();
        let rms = (soma / QUADRO as f64).sqrt();
        let limiar = (piso * 3.0).max(350.0);
        if std::env::var("OP_DEPURAR").is_ok() {
            eprintln!("rms={rms:.0} piso={piso:.0} limiar={limiar:.0} falando={falando} abaixo={abaixo_ms}");
        }
        if rms > limiar {
            acima_ms += 20;
            abaixo_ms = 0;
        } else {
            abaixo_ms += 20;
            acima_ms = 0;
            piso = piso * 0.98 + rms * 0.02;
        }
        if segurar_em.is_some_and(|t| Instant::now() >= t) {
            segurar_em = None;
            if limpar_ruido {
                limpar_ruido = false;
                let _ = escuta::mandar_tecla("CTRL", "u", &operador);
            }
            solto = Arc::new(AtomicBool::new(false));
            mao = Some(segurar(operador.clone(), solto.clone()));
            segurando_desde = Instant::now();
        }
        if enviar_em.is_some_and(|t| Instant::now() >= t) {
            enviar_em = None;
            let _ = escuta::mandar_tecla("", "Return", &operador);
            crate::tempo::marcar("enter", json!({ "via": "conversa" }));
            if resposta {
                // Segunda tentativa, como na tecla 8: cobre transcrição lenta (o gancho ignora repetida).
                std::thread::sleep(Duration::from_millis(550));
                let _ = escuta::mandar_tecla("", "Return", &operador);
                fechar_em = Some(Instant::now());
            }
        }
        if !falando && acima_ms >= INICIO_MS {
            falando = true;
            houve_fala = true;
            fala_desde = Instant::now() - Duration::from_millis(INICIO_MS);
            em_aberto = None;
            marcar_alvo();
            crate::som::abaixar();
            crate::tempo::marcar_em((escuta::agora_ms() as u64).saturating_sub(INICIO_MS), "fala_inicio", json!({ "via": if resposta { "resposta" } else { "conversa" } }));
            avisou = false;
        }
        if falando && rms > limiar {
            ultima_fala = Instant::now();
            fala_ms += 20;
            // Só mostra "ouvindo" quando já é fala de verdade: um estalo, uma tecla ou um
            // clique não mexem na janelinha enquanto o Otto trabalha.
            if !avisou && fala_ms >= FALA_MINIMA_MS {
                avisou = true;
                crate::hud::mostrar("ouvindo", "", "");
            }
        }
        // Um estalo ou ruído curto não conta como fala: nada é enviado e a janelinha não muda.
        if falando && abaixo_ms >= silencio_ms && fala_ms < FALA_MINIMA_MS {
            crate::tempo::marcar("ruido", json!({ "fala_ms": fala_ms }));
            crate::som::voltar();
            // Um ruído mais longo (tosse) o ditado já ouviu: solta e volta a segurar com a caixa
            // limpa, para ele não entrar grudado no começo do próximo pedido.
            if fala_ms >= 100 && mao.is_some() {
                solto.store(true, Ordering::Relaxed);
                if let Some(m) = mao.take() {
                    let _ = m.join();
                }
                segurar_em = Some(Instant::now() + Duration::from_millis(250));
                limpar_ruido = true;
            }
            falando = false;
            houve_fala = false;
            fala_ms = 0;
            continue;
        }
        // Quanto silêncio encerra esta fala. Comando curto fecha no tempo de sempre; fala
        // comprida ganha fôlego para a pausa de quem pensa; e frase que a caixa mostra parada
        // em "que", "para", "aquele" ou vírgula espera mais um pouco.
        let mut limite = silencio_ms;
        if adaptavel && falando && abaixo_ms >= silencio_ms {
            let dita_ms = (fala_desde.elapsed().as_millis() as u64).saturating_sub(abaixo_ms);
            // A caixa só é lida quando faria diferença (uma vez por fala).
            let aberta = extra_por_duracao(dita_ms) < EXTRA_ABERTA_MS && *em_aberto.get_or_insert_with(|| frase_em_aberto(&texto_da_caixa()));
            limite = limite_de_silencio(silencio_ms, dita_ms, aberta);
        }
        // Fim de frase: fala seguida de silêncio. Solta, envia e volta a segurar.
        if falando && abaixo_ms >= limite {
            falando = false;
            houve_fala = false;
            fala_ms = 0;
            frases += 1;
            crate::tempo::marcar_em((escuta::agora_ms() as u64).saturating_sub(abaixo_ms), "fala_fim", json!({ "silencio_ms": limite, "aberta": em_aberto.unwrap_or(false) }));
            // Solta por um instante (o Claude Code fecha a transcrição da frase), volta a
            // segurar e só então manda Enter. Tudo por prazos, sem parar de ler o microfone.
            crate::hud::mostrar("entendendo", "", "");
            crate::som::voltar();
            solto.store(true, Ordering::Relaxed);
            if let Some(m) = mao.take() {
                let _ = m.join();
            }
            let agora = Instant::now();
            // Na resposta a uma prévia é uma frase só: não volta a segurar.
            segurar_em = (!resposta).then(|| agora + Duration::from_millis(soltar_ms));
            enviar_em = Some(agora + Duration::from_millis(enviar_ms));
        } else if !falando && !houve_fala && segurar_em.is_none() && mao.is_some() && segurando_desde.elapsed() > RENOVAR {
            // Escuta longa sem fala: renova, para não depender de limite do cliente.
            solto.store(true, Ordering::Relaxed);
            if let Some(m) = mao.take() {
                let _ = m.join();
            }
            std::thread::sleep(Duration::from_millis(300));
            let _ = escuta::mandar_tecla("CTRL", "u", &operador);
            solto = Arc::new(AtomicBool::new(false));
            mao = Some(segurar(operador.clone(), solto.clone()));
            segurando_desde = Instant::now();
        }
    }
    solto.store(true, Ordering::Relaxed);
    if let Some(m) = mao.take() {
        let _ = m.join();
    }
    let _ = mic.kill();
    let _ = mic.wait();
    marcar_conversa(false);
    if !resposta {
        let _ = std::fs::remove_file(arquivo_mudo());
    }
    if dono(&eu) {
        let _ = std::fs::remove_file(pidfile());
    }
    // Encerrada com `--enviar` no meio de uma frase: envia o que foi dito. Senão, limpa a caixa.
    let enviar_resto = std::fs::remove_file(marca_enviar()).is_ok() && houve_fala;
    if enviar_resto {
        frases += 1;
        crate::hud::mostrar("entendendo", "", "");
        std::thread::sleep(Duration::from_millis(enviar_ms));
        let _ = escuta::mandar_tecla("", "Return", &operador);
    } else {
        std::thread::sleep(Duration::from_millis(300));
        if resposta && frases > 0 {
            // A frase já foi enviada; o gancho mostra o resultado.
        } else if let (true, Some(p)) = (resposta, crate::envio::pendente()) {
            // Ninguém respondeu: fecha o microfone e deixa a pergunta na tela.
            let _ = escuta::mandar_tecla("CTRL", "u", &operador);
            crate::hud::pergunta_da_previa(&p.para, &p.texto, "");
        } else {
            let _ = escuta::mandar_tecla("CTRL", "u", &operador);
            crate::hud::mostrar("feito", "Parei de ouvir", "");
        }
    }
    Ok(json!({ "ok": true, "frases": frases }))
}

#[cfg(test)]
mod testes_fim_de_fala {
    /// Conta em quantos pedidos uma fala é partida: trechos (fala_ms, pausa_ms depois).
    fn pedidos(trechos: &[(u64, u64)], aberta: bool, adaptavel: bool) -> usize {
        let (mut n, mut dita) = (0, 0u64);
        for (fala, pausa) in trechos {
            dita += fala;
            let limite = if adaptavel { super::limite_de_silencio(900, dita, aberta) } else { 900 };
            if *pausa >= limite {
                n += 1;
                dita = 0;
            } else {
                dita += pausa;
            }
        }
        n
    }

    #[test]
    fn pausas_no_meio_da_frase() {
        // Comando curto: fecha no tempo de sempre, com ou sem o ajuste.
        assert_eq!(super::limite_de_silencio(900, 600, false), 900);
        assert_eq!(super::limite_de_silencio(900, 2400, false), 900);
        // "…usando o meu mo" (9,9 s), pausa de 1,27 s, "deixar o meu foco, né?": antes 2 pedidos, agora 1.
        assert_eq!(pedidos(&[(9900, 1270), (1500, 3000)], false, false), 2);
        assert_eq!(pedidos(&[(9900, 1270), (1500, 3000)], false, true), 1);
        // Fala média com pausa de 0,98 s: junta. Com 1,4 s: fecha.
        assert_eq!(pedidos(&[(3400, 980), (2000, 3000)], false, true), 1);
        assert_eq!(pedidos(&[(3400, 1400), (2000, 3000)], false, true), 2);
        // Frase curta em aberto ("É,") com pausa de 1,38 s: junta; fechada, não.
        assert_eq!(pedidos(&[(500, 1380), (4000, 3000)], true, true), 1);
        assert_eq!(pedidos(&[(500, 1380), (4000, 3000)], false, true), 2);
        // Dois comandos curtos seguidos continuam dois pedidos.
        assert_eq!(pedidos(&[(900, 1000), (900, 2000)], false, true), 2);
        // Fala longa com três pausas de 1,5 s: um pedido só; nunca passa de 1,6 s de espera.
        assert_eq!(pedidos(&[(8000, 1500), (7000, 1500), (9000, 1500), (5000, 1700)], false, true), 1);
        assert_eq!(super::limite_de_silencio(900, 60_000, true), 1600);
    }

    #[test]
    fn fim_de_fala_adaptavel() {
        assert_eq!(super::extra_por_duracao(600), 0);
        assert_eq!(super::extra_por_duracao(3400), 400);
        assert_eq!(super::extra_por_duracao(9900), 700);
        for f in ["Que você usasse lá aquele", "Abre o navegador e", "É,", "Pede para ele mudar o nome para", "quero que"] {
            assert!(super::frase_em_aberto(f), "{f}");
        }
        for f in ["Abre o Brave.", "Volta", "Fecha essa aba", "", "Tem mais alguma que terminou?"] {
            assert!(!super::frase_em_aberto(f), "{f}");
        }
    }
}
