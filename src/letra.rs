//! Escrever e desenhar à mão com o ponteiro. A forma das letras vem do gerador de caligrafia
//! do Slate (`tinta-lab caderno-gerar`), linha a linha; o traço é feito ao vivo, arrastando o
//! ponteiro virtual sobre a janela que estiver ali.
use crate::ponteiro::Caminho;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

/// No gerador, o topo das maiúsculas da primeira linha fica em y = 96, a margem esquerda em
/// x = 96, a maiúscula tem 28 de altura e as linhas ficam a 44 uma da outra (medido em
/// 22/12/2026 com "Hh").
const ORIGEM: (f64, f64) = (96.0, 96.0);
const MAIUSCULA: f64 = 28.0;
const ENTRELINHA: f64 = 44.0;

fn gerador() -> std::path::PathBuf {
    std::env::var_os("OP_LETRA").map(Into::into).unwrap_or_else(|| {
        std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("repo/Active/slate/target/release/tinta-lab") // só com o Slate do autor; OP_LETRA aponta outro gerador
    })
}

/// Traços da letra para o texto, em unidades do gerador (origem no canto da primeira linha).
fn tracos_do_texto(texto: &str) -> Result<Vec<Caminho>> {
    let g = gerador();
    ensure!(g.exists(), "não achei o gerador de letra do Slate em {}", g.display());
    let pasta = crate::acao::pasta_estado().join("letra");
    std::fs::create_dir_all(&pasta)?;
    let (roteiro, saida) = (pasta.join(format!("{}.txt", std::process::id())), pasta.join(format!("{}.json", std::process::id())));
    std::fs::write(&roteiro, format!("{}\n", texto.trim_end()))?;
    let o = std::process::Command::new(&g).arg("caderno-gerar").arg(&roteiro).arg(&saida).output().context("não consegui rodar o gerador de letra")?;
    let lido = std::fs::read(&saida);
    let _ = std::fs::remove_file(&roteiro);
    let _ = std::fs::remove_file(&saida);
    ensure!(o.status.success(), "o gerador de letra recusou o texto: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""));
    let v: Value = serde_json::from_slice(&lido?)?;
    let mut caminhos = Vec::new();
    for t in v["tracos"].as_array().cloned().unwrap_or_default() {
        let p: Vec<f64> = t["p"].as_array().map(|a| a.iter().filter_map(|n| n.as_f64()).collect()).unwrap_or_default();
        let c: Caminho = p.chunks(3).filter(|c| c.len() >= 2).map(|c| (c[0] / 100.0 - ORIGEM.0, c[1] / 100.0 - ORIGEM.1)).collect();
        if !c.is_empty() {
            caminhos.push(c);
        }
    }
    ensure!(!caminhos.is_empty(), "o gerador não devolveu traço para esse texto");
    Ok(caminhos)
}

/// Tira pontos colados demais: na tela, um ponto a cada `passo` pixels basta.
fn rarear(c: &Caminho, passo: f64) -> Caminho {
    let mut r: Caminho = Vec::with_capacity(c.len() / 2 + 2);
    for (i, p) in c.iter().enumerate() {
        match r.last() {
            Some(u) if i + 1 < c.len() && ((p.0 - u.0).powi(2) + (p.1 - u.1).powi(2)).sqrt() < passo => {}
            _ => r.push(*p),
        }
    }
    r
}

/// Tremor pequeno e repetível (a mão não faz reta perfeita).
fn tremor(semente: f64, i: usize) -> f64 {
    let x = (semente * 12.9898 + i as f64 * 78.233).sin() * 43758.5453;
    (x - x.floor()) - 0.5
}

fn reta(a: (f64, f64), b: (f64, f64)) -> Caminho {
    let d = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let n = ((d / 5.0).ceil() as usize).max(2);
    // Normal à reta, para uma barriga leve.
    let (nx, ny) = if d > 0.0 { (-(b.1 - a.1) / d, (b.0 - a.0) / d) } else { (0.0, 0.0) };
    let barriga = (d * 0.012).min(2.2) * if tremor(a.0 + b.1, 1) > 0.0 { 1.0 } else { -1.0 };
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let arco = (t * std::f64::consts::PI).sin() * barriga + tremor(a.0 + a.1 + b.0, i) * 0.5;
            (a.0 + (b.0 - a.0) * t + nx * arco, a.1 + (b.1 - a.1) * t + ny * arco)
        })
        .collect()
}

fn elipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Caminho {
    let n = (((rx + ry) * 0.9) as usize).clamp(16, 90);
    let inicio = -1.9 + tremor(cx + cy, 3) * 0.6;
    // Passa um pouco do ponto de partida, como quem fecha o círculo à mão.
    let voltas = 1.0 + 0.06;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let a = inicio + t * voltas * std::f64::consts::TAU;
            let r = 1.0 + (t - 0.5) * 0.035 + tremor(cx - cy, i) * 0.012;
            (cx + rx * r * a.cos(), cy + ry * r * a.sin())
        })
        .collect()
}

fn n(v: &Value, i: usize) -> Result<f64> {
    v.get(i).and_then(Value::as_f64).with_context(|| format!("falta o {}º número em {v}", i + 1))
}

/// Uma figura vira um ou mais traços. Pontos em pixels do monitor, como em `op clicar`.
fn figura(f: &Value) -> Result<Vec<Caminho>> {
    let o = f.as_object().filter(|o| o.len() == 1).context("cada figura é um objeto com uma chave: linha, seta, circulo, elipse, retangulo, ponto ou caminho")?;
    let (tipo, v) = o.iter().next().unwrap();
    Ok(match tipo.as_str() {
        "linha" => vec![reta((n(v, 0)?, n(v, 1)?), (n(v, 2)?, n(v, 3)?))],
        "seta" => {
            let (a, b) = ((n(v, 0)?, n(v, 1)?), (n(v, 2)?, n(v, 3)?));
            let ang = (b.1 - a.1).atan2(b.0 - a.0);
            let t = (((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() * 0.18).clamp(8.0, 16.0);
            let asa = |d: f64| (b.0 - t * (ang + d).cos(), b.1 - t * (ang + d).sin());
            vec![reta(a, b), vec![asa(0.45), b, asa(-0.45)]]
        }
        "circulo" => vec![elipse(n(v, 0)?, n(v, 1)?, n(v, 2)?, n(v, 2)?)],
        "elipse" => vec![elipse(n(v, 0)?, n(v, 1)?, n(v, 2)?, n(v, 3)?)],
        "retangulo" => {
            let (x, y, l, a) = (n(v, 0)?, n(v, 1)?, n(v, 2)?, n(v, 3)?);
            vec![reta((x, y), (x + l, y)), reta((x + l, y), (x + l, y + a)), reta((x + l, y + a), (x, y + a)), reta((x, y + a), (x, y))]
        }
        // Bolinha cheia: uma espiral pequena.
        "ponto" => {
            let (x, y) = (n(v, 0)?, n(v, 1)?);
            let r = v.get(2).and_then(Value::as_f64).unwrap_or(4.0).clamp(1.5, 14.0);
            let voltas = (r / 1.4).ceil();
            let passos = (voltas * 14.0) as usize;
            vec![(0..=passos).map(|i| { let t = i as f64 / passos as f64; let a = t * voltas * std::f64::consts::TAU; (x + r * t * a.cos(), y + r * t * a.sin()) }).collect()]
        }
        "caminho" => {
            let pts: Caminho = v.as_array().context("caminho: lista de [x, y]")?.iter().map(|p| Ok((n(p, 0)?, n(p, 1)?))).collect::<Result<_>>()?;
            ensure!(pts.len() >= 2, "caminho com menos de dois pontos");
            vec![pts]
        }
        outro => bail!("figura desconhecida: {outro} (use linha, seta, circulo, elipse, retangulo, ponto ou caminho)"),
    })
}

pub(crate) fn executar(r: &crate::acao::Referencia, caminhos: Vec<Caminho>, ritmo: f64) -> Result<usize> {
    crate::acao::verificar_pausa()?;
    for c in &caminhos {
        for (x, y) in c {
            ensure!(*x >= 0.0 && *y >= 0.0 && *x < r.largura as f64 && *y < r.altura as f64, "o traço sairia da tela ({:.0}, {:.0}) em {}x{}; comece mais para dentro ou diminua", x, y, r.largura, r.altura);
        }
    }
    // Não desenha sobre o terminal do próprio Otto.
    if let Some((x, y)) = caminhos.first().and_then(|c| c.first()) {
        let (gx, gy) = (r.x + *x as i64, r.y + *y as i64);
        let ativa = crate::hypr::janela_ativa()?.map(|j| j.workspace.id);
        if let Some(j) = crate::hypr::janelas()?.into_iter().filter(|j| Some(j.workspace.id) == ativa && !j.hidden).find(|j| (j.at[0]..j.at[0] + j.size[0]).contains(&gx) && (j.at[1]..j.at[1] + j.size[1]).contains(&gy)) {
            ensure!(!crate::acao::proprio(&j.class), "esse ponto é o meu próprio terminal; nele eu não desenho");
        }
    }
    crate::ponteiro::tracar(&r.monitor, r.largura, r.altura, &caminhos, ritmo, crate::acao::verificar_pausa)
}

/// `op escrever-mao X Y "TEXTO" [--tamanho PX] [--ritmo MS]`: escreve o texto à mão a partir
/// do ponto (canto de cima, à esquerda, da primeira linha). Fórmulas entre `$…$`.
pub fn escrever(r: &crate::acao::Referencia, args: &[String]) -> Result<Value> {
    let mut a = args.to_vec();
    let mut opcao = |nome: &str| a.iter().position(|x| x == nome).filter(|i| i + 1 < a.len()).map(|i| { let v = a.remove(i + 1); a.remove(i); v });
    let tamanho: f64 = opcao("--tamanho").map(|v| v.parse()).transpose().context("--tamanho inválido")?.unwrap_or(MAIUSCULA);
    let ritmo: f64 = opcao("--ritmo").map(|v| v.parse()).transpose().context("--ritmo inválido")?.unwrap_or(0.35);
    ensure!((8.0..=160.0).contains(&tamanho), "--tamanho entre 8 e 160 (altura da maiúscula em pixels)");
    ensure!(a.len() >= 3, "use: op escrever-mao X Y \"TEXTO\" [--tamanho PX]");
    let (x, y): (f64, f64) = (a[0].parse().context("X inválido")?, a[1].parse().context("Y inválido")?);
    let texto = a[2..].join(" ");
    ensure!(!texto.trim().is_empty() && texto.chars().count() <= 600, "texto vazio ou longo demais (até 600 caracteres por vez)");
    let s = tamanho / MAIUSCULA;
    let brutos = tracos_do_texto(&texto)?;
    let (mut direita, mut baixo) = (0.0f64, 0.0f64);
    let caminhos: Vec<Caminho> = brutos
        .iter()
        .map(|c| {
            let c: Caminho = c.iter().map(|(px, py)| (x + px * s, y + py * s)).collect();
            for (px, py) in &c {
                direita = direita.max(*px);
                baixo = baixo.max(*py);
            }
            rarear(&c, 1.4)
        })
        .collect();
    let linhas = (((baixo - y) / s - MAIUSCULA * 0.6) / ENTRELINHA).floor().max(0.0) as i64 + 1;
    let t = std::time::Instant::now();
    let feitos = executar(r, caminhos, ritmo.clamp(0.02, 20.0))?;
    Ok(json!({
        "ok": true, "tracos": feitos, "linhas": linhas, "ms": t.elapsed().as_millis() as u64,
        "ate_x": direita.round() as i64, "ate_y": baixo.round() as i64,
        "proxima_linha_y": (y + linhas as f64 * ENTRELINHA * s).round() as i64,
        "entrelinha": (ENTRELINHA * s).round() as i64,
    }))
}

/// `op desenhar 'JSON' [--ritmo MS]`: figuras à mão. Lista de
/// {"linha":[x1,y1,x2,y2]} {"seta":[x1,y1,x2,y2]} {"circulo":[x,y,r]} {"elipse":[x,y,rx,ry]}
/// {"retangulo":[x,y,l,a]} {"ponto":[x,y,r]} {"caminho":[[x,y],…]}.
pub fn desenhar(r: &crate::acao::Referencia, args: &[String]) -> Result<Value> {
    let mut a = args.to_vec();
    let ritmo: f64 = match a.iter().position(|x| x == "--ritmo").filter(|i| i + 1 < a.len()) {
        Some(i) => { let v = a.remove(i + 1); a.remove(i); v.parse().context("--ritmo inválido")? }
        None => 0.8,
    };
    let v: Value = serde_json::from_str(&a.join(" ")).context("desenhar: JSON inválido (esperado uma lista de figuras)")?;
    let figuras = v.as_array().context("desenhar: esperado uma lista de figuras")?;
    ensure!(!figuras.is_empty() && figuras.len() <= 200, "de 1 a 200 figuras por vez");
    let mut caminhos = Vec::new();
    for f in figuras {
        caminhos.extend(figura(f)?);
    }
    let t = std::time::Instant::now();
    let feitos = executar(r, caminhos, ritmo.clamp(0.02, 20.0))?;
    Ok(json!({ "ok": true, "tracos": feitos, "ms": t.elapsed().as_millis() as u64 }))
}
