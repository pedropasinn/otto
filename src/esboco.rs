//! Desenho a partir de uma imagem de referência: contornos e sombreado por hachura, traço a
//! traço com o ponteiro, como um desenhista que copia uma foto a lápis. A conversão de
//! formato fica com o ImageMagick (`magick`); o resto é feito aqui.
use crate::ponteiro::Caminho;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::process::Command;

struct Cinza {
    l: usize,
    a: usize,
    p: Vec<u8>,
    /// Com foco, o desenho se desfaz perto das bordas (o fundo some, fica a figura).
    foco: bool,
}

impl Cinza {
    /// Escuro em 0..1 no ponto (com interpolação); fora da imagem é branco.
    fn escuro(&self, x: f64, y: f64) -> f64 {
        if x < 0.0 || y < 0.0 || x >= (self.l - 1) as f64 || y >= (self.a - 1) as f64 {
            return 0.0;
        }
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let v = |i: usize, j: usize| self.p[j * self.l + i] as f64;
        let c = v(x0, y0) * (1.0 - fx) * (1.0 - fy) + v(x0 + 1, y0) * fx * (1.0 - fy) + v(x0, y0 + 1) * (1.0 - fx) * fy + v(x0 + 1, y0 + 1) * fx * fy;
        (1.0 - c / 255.0) * self.peso(x, y)
    }

    fn peso(&self, x: f64, y: f64) -> f64 {
        if !self.foco {
            return 1.0;
        }
        let (rx, ry) = ((x / self.l as f64 - 0.5) * 2.0, (y / self.a as f64 - 0.5) * 2.0);
        let r = (rx * rx + ry * ry).sqrt();
        let t = ((1.04 - r) / 0.42).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Roda o `magick` e lê a saída PGM (P5) ou PPM (P6): largura, altura e os bytes.
fn pnm(args: &[&str], formato: &str, magia: &str, canais: usize) -> Result<(usize, usize, Vec<u8>)> {
    let o = Command::new("magick").args(args).arg(format!("{formato}:-")).output().context("preciso do ImageMagick (magick) para ler a imagem")?;
    ensure!(o.status.success(), "não consegui ler a imagem: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or(""));
    let b = o.stdout;
    // Cabeçalho: "P5\nL A\n255\n" e depois os bytes.
    let mut campos = Vec::new();
    let mut i = 0;
    while campos.len() < 4 && i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let ini = i;
        while i < b.len() && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        campos.push(String::from_utf8_lossy(&b[ini..i]).to_string());
    }
    ensure!(campos.len() == 4 && campos[0] == magia, "imagem em formato inesperado");
    let (l, a): (usize, usize) = (campos[1].parse()?, campos[2].parse()?);
    let dados = b[i + 1..].to_vec();
    ensure!(dados.len() >= l * a * canais && l > 8 && a > 8, "imagem pequena ou truncada");
    Ok((l, a, dados))
}

fn pgm(args: &[&str]) -> Result<Cinza> {
    let (l, a, p) = pnm(args, "pgm", "P5", 1)?;
    Ok(Cinza { l, a, p, foco: false })
}

fn ruido(a: f64, b: f64) -> f64 {
    let x = (a * 12.9898 + b * 78.233).sin() * 43758.5453;
    x - x.floor()
}

/// Segue os pixels de contorno e devolve cada fio como um caminho.
fn contornos(e: &Cinza) -> Vec<Caminho> {
    let (l, a) = (e.l as i64, e.a as i64);
    let mut livre: Vec<bool> = e.p.iter().take(e.l * e.a).map(|v| *v > 127).collect();
    let viz = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
    let mut saida = Vec::new();
    for y0 in 0..a {
        for x0 in 0..l {
            if !livre[(y0 * l + x0) as usize] {
                continue;
            }
            livre[(y0 * l + x0) as usize] = false;
            let mut fio: std::collections::VecDeque<(i64, i64)> = [(x0, y0)].into();
            for frente in [true, false] {
                loop {
                    let (x, y) = if frente { *fio.back().unwrap() } else { *fio.front().unwrap() };
                    let prox = viz.iter().map(|(dx, dy)| (x + dx, y + dy)).find(|(nx, ny)| *nx >= 0 && *ny >= 0 && *nx < l && *ny < a && livre[(ny * l + nx) as usize]);
                    match prox {
                        Some((nx, ny)) => {
                            livre[(ny * l + nx) as usize] = false;
                            if frente { fio.push_back((nx, ny)) } else { fio.push_front((nx, ny)) }
                        }
                        None => break,
                    }
                }
            }
            if fio.len() >= 7 {
                // Um ponto a cada três, suavizado pela média dos vizinhos.
                let f: Vec<(f64, f64)> = fio.iter().map(|(x, y)| (*x as f64, *y as f64)).collect();
                let n = f.len();
                let mut c: Caminho = (0..n)
                    .step_by(3)
                    .map(|i| {
                        let (a, b) = (i.saturating_sub(2), (i + 2).min(n - 1));
                        let m = (b - a + 1) as f64;
                        (f[a..=b].iter().map(|p| p.0).sum::<f64>() / m, f[a..=b].iter().map(|p| p.1).sum::<f64>() / m)
                    })
                    .collect();
                c.push(f[n - 1]);
                saida.push(c);
            }
        }
    }
    saida
}

/// Uma camada de hachura: riscos paralelos onde a imagem é mais escura que o limiar.
fn hachura(t: &Cinza, angulo: f64, passo: f64, limiar: f64, semente: f64, saida: &mut Vec<Caminho>) {
    let (cx, cy) = (t.l as f64 / 2.0, t.a as f64 / 2.0);
    let diag = (cx * cx + cy * cy).sqrt();
    let (dx, dy) = (angulo.to_radians().cos(), angulo.to_radians().sin());
    let (nx, ny) = (-dy, dx);
    let mut c = -diag;
    let mut linha = 0.0;
    while c <= diag {
        linha += 1.0;
        let desloc = c + (ruido(linha, semente) - 0.5) * passo * 0.5;
        let (ox, oy) = (cx + nx * desloc, cy + ny * desloc);
        let mut inicio: Option<f64> = None;
        let mut limite = 30.0 + ruido(linha, semente + 1.0) * 50.0;
        let mut s = -diag;
        // Vai e volta em linhas alternadas, como a mão faz.
        let fechar = |de: f64, ate: f64, saida: &mut Vec<Caminho>| {
            if ate - de < 3.0 {
                return;
            }
            let n = (((ate - de) / 6.0).ceil() as usize).max(1);
            let mut p: Caminho = (0..=n)
                .map(|i| {
                    let u = de + (ate - de) * i as f64 / n as f64;
                    let tr = (ruido(u, desloc + semente) - 0.5) * 0.9;
                    (ox + dx * u + nx * tr, oy + dy * u + ny * tr)
                })
                .collect();
            if (linha as i64) % 2 == 0 {
                p.reverse();
            }
            saida.push(p);
        };
        while s <= diag {
            let d = t.escuro(ox + dx * s, oy + dy * s);
            let dentro = d > limiar + (ruido(s * 0.07, desloc) - 0.5) * 0.10;
            match (dentro, inicio) {
                (true, None) => inicio = Some(s),
                (true, Some(i)) if s - i > limite => {
                    fechar(i, s, saida);
                    inicio = Some(s + 2.0);
                    limite = 30.0 + ruido(s, desloc) * 50.0;
                }
                (false, Some(i)) => {
                    fechar(i, s, saida);
                    inicio = None;
                }
                _ => {}
            }
            s += 1.0;
        }
        if let Some(i) = inicio {
            fechar(i, diag, saida);
        }
        c += passo;
    }
}

/// Paleta fixa do aplicativo, na ordem do painel: quatro páginas (vivas, escuras, médias,
/// claras) de oito cores. Os hex são aproximados; o que importa é a vizinhança entre eles.
const PALETA: [(&str, u32); 32] = [
    ("preto", 0x1e1e1e), ("azul-marinho", 0x1d3b8f), ("laranja", 0xf5871f), ("vermelho", 0xe03131),
    ("amarelo", 0xfcc419), ("verde", 0x2f9e44), ("azul", 0x1c7ed6), ("roxo", 0x7b3fc4),
    ("cinza-chumbo", 0x495057), ("petróleo", 0x0b5c6b), ("marrom", 0x7a4a21), ("vinho", 0x7d1f33),
    ("oliva", 0x6b6b1f), ("verde-escuro", 0x1f5c2e), ("azul-acinzentado", 0x4a6079), ("roxo-escuro", 0x4b2a73),
    ("cinza", 0x868e96), ("turquesa", 0x1fb5ad), ("coral", 0xff7f6a), ("rosa", 0xf06595),
    ("mostarda", 0xd4a017), ("verde-claro", 0x8ccf5a), ("azul-céu", 0x5bb8f0), ("lilás", 0xb48be0),
    ("cinza-claro", 0xced4da), ("menta", 0xb5ead0), ("pêssego", 0xffd0a8), ("rosa-claro", 0xfcc9d9),
    ("amarelo-claro", 0xfff0a6), ("verde-água", 0xa9e3de), ("azul-claro", 0xbcdcf7), ("lavanda", 0xd9cdf5),
];
const PRETO: usize = 0;
const NENHUMA: u8 = 255;
/// O plano nunca passa disso: cada cor é uma troca manual no painel.
const MAX_CORES: usize = 10;
/// Abaixo dessa intensidade o lápis nem encosta (papel branco).
const MINIMO: f64 = 0.10;
/// Detalhe fino que vira risco preto: desconta o piso (ruído) e amplia o resto.
const DET_PISO: f32 = 0.04;
const DET_GANHO: f32 = 2.2;

/// CIE Lab (D65) a partir de sRGB: distância aqui acompanha o olho, o que RGB cru não faz.
fn lab(r: u8, g: u8, b: u8) -> [f64; 3] {
    let lin = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (x, y, z) = (f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047), f(0.2126 * r + 0.7152 * g + 0.0722 * b), f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn lab_paleta(i: usize) -> [f64; 3] {
    let h = PALETA[i].1;
    lab((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

/// A foto repartida entre os lápis: para cada ponto, qual cor, com que força (`t`, de 0 a 1)
/// e quanto de preto vai por cima (`k`) para chegar ao escuro que o lápis sozinho não dá.
/// `base` é o lápis claro do mesmo matiz que vai por baixo (força `tb`), quando existe.
struct Pintura {
    l: usize,
    a: usize,
    cor: Vec<u8>,
    t: Vec<f32>,
    base: Vec<u8>,
    tb: Vec<f32>,
    k: Vec<f32>,
}

impl Pintura {
    /// Intensidade da camada da cor `c` no pixel `i`. A do preto soma o que é preto mesmo
    /// com a sombra que falta nas outras cores.
    fn forca(&self, c: usize, i: usize) -> f64 {
        if self.cor[i] as usize == c {
            self.t[i] as f64
        } else if self.base[i] as usize == c {
            self.tb[i] as f64
        } else if c == PRETO {
            self.k[i] as f64
        } else {
            0.0
        }
    }

    /// A camada como imagem de cinza (escuro = força), para reusar a hachura.
    fn mascara(&self, c: usize, foco: bool) -> Cinza {
        let p = (0..self.l * self.a).map(|i| 255 - (self.forca(c, i) * 255.0).round() as u8).collect();
        Cinza { l: self.l, a: self.a, p, foco }
    }
}

/// Reparte os pixels (já em Lab) entre as cores permitidas. O risco sobre papel branco
/// clareia a cor, então cada lápis cobre todo o segmento branco→cor; entre dois que servem,
/// ganha o que cobre mais cheio (tom claro com lápis claro fica liso, com lápis forte fica ralo).
fn repartir(px: &[[f32; 3]], l: usize, a: usize, permitidas: &[usize]) -> Pintura {
    // O L pesa menos que o matiz: escuro que falta o preto completa, matiz errado não tem conserto.
    const PESO_L: f64 = 0.6;
    // Risco ralo de lápis escuro vira listra; de lápis claro, quase não se nota.
    const RALO: f64 = 0.25;
    let labs: Vec<(usize, [f64; 3], f64)> = permitidas
        .iter()
        .map(|i| {
            let c = lab_paleta(*i);
            let v = [(c[0] - 100.0) * PESO_L, c[1], c[2]];
            let vv = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            (*i, v, vv)
        })
        .collect();
    let l_preto = lab_paleta(PRETO)[0];
    let vetor = |q: &[f32; 3]| [(q[0] as f64 - 100.0) * PESO_L, q[1] as f64, q[2] as f64];
    let forca = |u: &[f64; 3], v: &[f64; 3], vv: f64| ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / vv).clamp(0.0, 1.0);
    let mut cor: Vec<u8> = px
        .iter()
        .map(|q| {
            let u = vetor(q);
            let mut melhor = (f64::MAX, 0);
            for (n, (_, v, vv)) in labs.iter().enumerate() {
                let t = forca(&u, v, *vv);
                let d = ((u[0] - t * v[0]).powi(2) + (u[1] - t * v[1]).powi(2) + (u[2] - t * v[2]).powi(2)).sqrt() + RALO * vv.sqrt() * (1.0 - t);
                if d < melhor.0 {
                    melhor = (d, n);
                }
            }
            melhor.1 as u8
        })
        .collect();
    // Cada ponto fica com a cor mais votada na vizinhança: sem isso a fronteira entre dois
    // lápis parecidos vira confete, e a hachura sai em toquinhos.
    for _ in 0..2 {
        let antes = cor.clone();
        let mut votos = vec![0u8; labs.len()];
        for y in 2..a.saturating_sub(2) {
            for x in 2..l.saturating_sub(2) {
                votos.iter_mut().for_each(|v| *v = 0);
                for j in y - 2..=y + 2 {
                    for i in x - 2..=x + 2 {
                        votos[antes[j * l + i] as usize] += 1;
                    }
                }
                let aqui = antes[y * l + x];
                let (mais, n) = votos.iter().enumerate().max_by_key(|(_, v)| **v).map(|(i, v)| (i as u8, *v)).unwrap();
                if n > votos[aqui as usize] {
                    cor[y * l + x] = mais;
                }
            }
        }
    }
    // Lápis escuro em risco ralo deixa o papel aparecendo entre os riscos. Se há no plano um
    // lápis claro no mesmo caminho branco→cor (pêssego para o marrom, coral para o vermelho),
    // ele entra por baixo e o escuro só completa o que falta, como se faz à mão.
    let bases: Vec<Option<(usize, f64)>> = labs
        .iter()
        .map(|(c, v, vv)| {
            let cand = labs.iter().filter(|(b, ..)| b != c && *b != PRETO && *c != PRETO).filter_map(|(b, w, ww)| {
                let s = (w[0] * v[0] + w[1] * v[1] + w[2] * v[2]) / vv;
                let fora = (ww - s * s * vv).max(0.0).sqrt();
                // Só serve de base quem é bem mais claro; dois claros vizinhos não se empilham.
                ((0.15..0.75).contains(&s) && fora < 18.0 && w[0] - v[0] > 12.0 * PESO_L).then_some((fora, *b, s))
            });
            cand.min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, b, s)| (b, s))
        })
        .collect();
    let n = px.len();
    let mut p = Pintura { l, a, cor: vec![NENHUMA; n], t: vec![0.0; n], base: vec![NENHUMA; n], tb: vec![0.0; n], k: vec![0.0; n] };
    for (n, q) in px.iter().enumerate() {
        let (c, v, vv) = &labs[cor[n] as usize];
        let t = forca(&vetor(q), v, *vv);
        p.cor[n] = *c as u8;
        p.t[n] = t as f32;
        if let Some((b, s)) = bases[cor[n] as usize] {
            p.base[n] = b as u8;
            p.tb[n] = (t / s).min(1.0) as f32;
            p.t[n] = ((t - s) / (1.0 - s)).max(0.0) as f32;
        }
        if *c != PRETO {
            // Sombra por cima da cor: só o que a cor, na força escolhida, não consegue dar
            // sozinha, e só onde o ponto é escuro e apagado. Preto sobre cor viva (o vermelho
            // fundo de uma pena, por exemplo) suja em vez de dar volume.
            let dado = 100.0 + t * (v[0] / PESO_L);
            let falta = ((dado - q[0] as f64) / (dado - l_preto).max(1.0)).clamp(0.0, 1.0);
            let fundo = ((72.0 - q[0] as f64) / 40.0).clamp(0.0, 1.0);
            let croma = ((q[1] * q[1] + q[2] * q[2]) as f64).sqrt();
            p.k[n] = (falta * fundo * (1.0 - croma / 65.0).clamp(0.0, 1.0)) as f32;
        }
    }
    p
}

/// Fração do papel em que a cor `c` chega a riscar (respeitando o foco). Onde ela só entra
/// como base de outra, o ponto vale `conta_base`: na escolha do plano a base é um luxo e não
/// pode tomar a vaga de uma cor que só ela mesma faz.
fn area(p: &Pintura, c: usize, tons: &Cinza, conta_base: f64) -> f64 {
    let mut n = 0.0;
    for y in 0..p.a {
        for x in 0..p.l {
            let i = y * p.l + x;
            if p.forca(c, i) * tons.peso(x as f64, y as f64) > MINIMO {
                n += if p.cor[i] as usize != c && p.base[i] as usize == c { conta_base } else { 1.0 };
            }
        }
    }
    n / (p.l * p.a) as f64
}

/// Escolhe as cores do desenho: reparte com a paleta toda, tira as de área desprezível e
/// reparte de novo só com as que ficaram (as retiradas caem na vizinha mais próxima). Devolve
/// (índice na paleta, fração da área) do mais claro ao mais escuro. O preto sempre entra,
/// porque leva os contornos.
fn planejar(px: &[[f32; 3]], l: usize, a: usize, tons: &Cinza, detalhe: &[f32]) -> (Pintura, Vec<(usize, f64)>) {
    let todas: Vec<usize> = (0..PALETA.len()).collect();
    let p = repartir(px, l, a, &todas);
    let mut usadas: Vec<(usize, f64)> = todas.iter().filter(|c| **c != PRETO).map(|c| (*c, area(&p, *c, tons, 0.1))).filter(|(_, f)| *f >= 0.0015).collect();
    // Sobrando cores, sai a que faz menos falta: área pequena e uma vizinha parecida para
    // herdar a região. A diferença de matiz pesa mais que a de claro/escuro (essa o preto e a
    // força do risco compensam), e a raiz da área protege o detalhe vivo: o amarelo de uma
    // asa faz mais falta ao desenho do que um terceiro cinza.
    let dist = |x: usize, y: usize| {
        let (p, q) = (lab_paleta(x), lab_paleta(y));
        ((0.3 * (p[0] - q[0])).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
    };
    while usadas.len() > MAX_CORES - 1 {
        let vizinha = |i: usize| (0..usadas.len()).filter(|j| *j != i).min_by(|x, y| dist(usadas[i].0, usadas[*x].0).total_cmp(&dist(usadas[i].0, usadas[*y].0))).unwrap();
        let viva = |c: usize| 1.0 + (lab_paleta(c)[1].powi(2) + lab_paleta(c)[2].powi(2)).sqrt() / 25.0;
        let falta = |i: usize| usadas[i].1.sqrt() * viva(usadas[i].0) * dist(usadas[i].0, usadas[vizinha(i)].0).min(dist(usadas[i].0, PRETO));
        let sai = (0..usadas.len()).min_by(|x, y| falta(*x).total_cmp(&falta(*y))).unwrap();
        let herda = vizinha(sai);
        usadas[herda].1 += usadas[sai].1;
        usadas.remove(sai);
    }
    let mut ficam: Vec<usize> = usadas.iter().map(|(c, _)| *c).collect();
    ficam.push(PRETO);
    let mut p = repartir(px, l, a, &ficam);
    // O miúdo que a mancha de cor apaga (pelo, dobra de pano, ruga) volta como risco preto leve.
    for (k, d) in p.k.iter_mut().zip(detalhe) {
        *k = k.max(*d);
    }
    let mut plano: Vec<(usize, f64)> = ficam.iter().map(|c| (*c, area(&p, *c, tons, 1.0))).filter(|(c, f)| *c == PRETO || *f > 0.0).collect();
    plano.sort_by(|x, y| lab_paleta(y.0)[0].total_cmp(&lab_paleta(x.0)[0]));
    (p, plano)
}

/// Os traços da camada de uma cor. `ordem` é a posição no plano e só serve para que cada
/// lápis risque numa direção própria. O preto leva também os contornos.
fn camada(p: &Pintura, c: usize, ordem: usize, tons: &Cinza, bordas: &Cinza) -> Vec<Caminho> {
    let mut saida: Vec<Caminho> = Vec::new();
    if c == PRETO {
        saida = contornos(bordas).into_iter().filter(|f| tons.peso(f[f.len() / 2].0, f[f.len() / 2].1) > 0.3).collect();
    }
    let m = p.mascara(c, tons.foco);
    // Seis camadas de uns 28% de cobertura cada; os limiares são as forças em que a soma delas
    // alcança a cobertura pedida (mesma conta do modo a lápis, com menos camadas).
    for (i, (ang, lim)) in [(45.0, MINIMO), (135.0, 0.33), (20.0, 0.56), (100.0, 0.73), (62.0, 0.85), (150.0, 0.94)].into_iter().enumerate() {
        hachura(&m, ang + ordem as f64 * 13.0, 3.2, lim, i as f64 * 7.3 + c as f64 * 3.1, &mut saida);
    }
    saida
}

fn hex(c: usize) -> String {
    format!("#{:06x}", PALETA[c].1)
}

/// SVG de conferência: cada grupo de traços com a cor real do lápis.
fn gravar_svg(arq: &str, l: usize, a: usize, grupos: &[(usize, &[Caminho])]) -> Result<()> {
    let mut svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{l}' height='{a}'><rect width='100%' height='100%' fill='white'/>");
    for (c, caminhos) in grupos {
        svg.push_str(&format!("<g fill='none' stroke='{}' stroke-opacity='0.85' stroke-width='0.9' stroke-linecap='round'>", hex(*c)));
        for f in caminhos.iter() {
            let pts: Vec<String> = f.iter().map(|(px, py)| format!("{px:.1},{py:.1}")).collect();
            svg.push_str(&format!("<polyline points='{}'/>", pts.join(" ")));
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    std::fs::write(arq, svg).with_context(|| format!("não consegui gravar {arq}"))
}

/// O desenho a lápis de cor. Como quem troca de lápis é o agente, clicando no painel, o
/// trabalho se divide em chamadas: `--cores` devolve o plano e `--cor NOME` risca uma camada.
#[allow(clippy::too_many_arguments)]
fn colorido(r: &crate::acao::Referencia, arq: &str, tam: &str, x: f64, y: f64, tons: &Cinza, so_plano: bool, cor: Option<String>, previa: Option<String>, ritmo: f64) -> Result<Value> {
    // Contorno mais exigente que o do lápis preto: aqui a cor já separa as formas.
    let bordas = pgm(&[arq, "-auto-orient", "-resize", tam, "-colorspace", "Gray", "-canny", "0x1.4+8%+22%", "-depth", "8"])?;
    // Um pouco borrada, para as cores formarem manchas inteiras e não confete.
    let (l, a, rgb) = pnm(&[arq, "-auto-orient", "-resize", tam, "-background", "white", "-alpha", "remove", "-colorspace", "sRGB", "-blur", "0x1.6", "-depth", "8"], "ppm", "P6", 3)?;
    ensure!(l == tons.l && a == tons.a, "a leitura em cores saiu com tamanho diferente da leitura em cinza");
    let px: Vec<[f32; 3]> = rgb.chunks_exact(3).take(l * a).map(|c| lab(c[0], c[1], c[2]).map(|v| v as f32)).collect();
    // Detalhe: quanto o ponto é mais escuro que a sua vizinhança (tom fino menos tom borrado).
    let largo = pgm(&[arq, "-auto-orient", "-resize", tam, "-colorspace", "Gray", "-contrast-stretch", "1%x1%", "-gamma", "1.15", "-blur", "0x5", "-depth", "8"])?;
    let detalhe: Vec<f32> = tons.p.iter().zip(&largo.p).take(l * a).map(|(f, g)| ((*g as f32 - *f as f32) / 255.0 - DET_PISO).max(0.0) * DET_GANHO).map(|d| d.min(0.6)).collect();
    let (pintura, plano) = planejar(&px, l, a, tons, &detalhe);
    let nomes = || plano.iter().map(|(c, _)| PALETA[*c].0).collect::<Vec<_>>().join(", ");
    let ficha = |c: usize, fracao: f64, tracos: usize| json!({ "nome": PALETA[c].0, "hex": hex(c), "pagina": c / 8 + 1, "posicao": c % 8 + 1, "fracao": (fracao * 1000.0).round() / 1000.0, "tracos": tracos });

    let todas = so_plano || cor.as_deref() == Some("todas");
    if todas {
        ensure!(so_plano || previa.is_some(), "--cor todas só serve com --previa ARQ.svg; para desenhar, chame uma vez por cor ({})", nomes());
        let camadas: Vec<Vec<Caminho>> = plano.iter().enumerate().map(|(i, (c, _))| camada(&pintura, *c, i, tons, &bordas)).collect();
        let grupos: Vec<(usize, &[Caminho])> = plano.iter().zip(&camadas).map(|((c, _), t)| (*c, t.as_slice())).collect();
        let mut saida = json!({
            "ok": true, "largura": l, "altura": a,
            "tracos": camadas.iter().map(|t| t.len()).sum::<usize>(),
            "cores": plano.iter().zip(&camadas).map(|((c, f), t)| ficha(*c, *f, t.len())).collect::<Vec<_>>(),
        });
        match (so_plano, previa) {
            // Com o plano, a prévia é uma pasta: uma folha por camada e a soma de todas.
            (true, Some(dir)) => {
                std::fs::create_dir_all(&dir).with_context(|| format!("não consegui criar {dir}"))?;
                for (i, g) in grupos.iter().enumerate() {
                    gravar_svg(&format!("{dir}/{:02}-{}.svg", i + 1, PALETA[g.0].0), l, a, &[*g])?;
                }
                gravar_svg(&format!("{dir}/todas.svg"), l, a, &grupos)?;
                saida["previa"] = json!(dir);
            }
            (false, Some(arq)) => {
                gravar_svg(&arq, l, a, &grupos)?;
                saida["previa"] = json!(arq);
            }
            _ => {}
        }
        return Ok(saida);
    }

    let nome = cor.unwrap_or_default();
    let Some(ordem) = plano.iter().position(|(c, _)| PALETA[*c].0 == nome) else {
        bail!("a cor \"{nome}\" não está no plano desta imagem; as cores são: {}", nomes());
    };
    let (c, fracao) = plano[ordem];
    let mut caminhos = camada(&pintura, c, ordem, tons, &bordas);
    if let Some(arq) = previa {
        gravar_svg(&arq, l, a, &[(c, caminhos.as_slice())])?;
        let mut saida = ficha(c, fracao, caminhos.len());
        saida["ok"] = json!(true);
        saida["previa"] = json!(arq);
        return Ok(saida);
    }
    if (a as f64 + y) >= r.altura as f64 || (l as f64 + x) >= r.largura as f64 {
        bail!("a imagem ficaria com {l}x{a} e não cabe a partir de ({x:.0}, {y:.0}) numa tela de {}x{}; diminua a LARGURA", r.largura, r.altura);
    }
    let max = (l as f64 - 1.0, a as f64 - 1.0);
    for f in caminhos.iter_mut() {
        for q in f.iter_mut() {
            *q = (x + q.0.clamp(0.0, max.0), y + q.1.clamp(0.0, max.1));
        }
    }
    let t = std::time::Instant::now();
    let feitos = crate::letra::executar(r, caminhos, ritmo.clamp(0.02, 20.0))?;
    let mut saida = ficha(c, fracao, feitos);
    saida["ok"] = json!(true);
    saida["ms"] = json!(t.elapsed().as_millis() as u64);
    // Para o agente saber qual lápis pegar em seguida.
    saida["proxima"] = json!(plano.get(ordem + 1).map(|(c, _)| PALETA[*c].0));
    Ok(saida)
}

/// `op desenhar-imagem ARQUIVO X Y LARGURA [--ritmo MS] [--so-contorno] [--fundo-inteiro]`: desenha a imagem à
/// mão, com contorno e sombreado, no retângulo que começa em (X, Y) e tem LARGURA pixels.
/// A lápis de cor: `--cores` devolve o plano (as cores da paleta que a foto pede, do claro ao
/// escuro) e `--cor NOME` desenha a camada de uma delas; `--cor todas` só existe com `--previa`.
pub fn desenhar(r: &crate::acao::Referencia, args: &[String]) -> Result<Value> {
    let mut a = args.to_vec();
    let so_contorno = a.iter().position(|x| x == "--so-contorno").map(|i| a.remove(i)).is_some();
    let inteiro = a.iter().position(|x| x == "--fundo-inteiro").map(|i| a.remove(i)).is_some();
    let ritmo: f64 = match a.iter().position(|x| x == "--ritmo").filter(|i| i + 1 < a.len()) {
        Some(i) => { let v = a.remove(i + 1); a.remove(i); v.parse().context("--ritmo inválido")? }
        None => 0.12,
    };
    // --previa ARQ.svg: grava os traços num arquivo em vez de desenhar (para afinar o método).
    let previa = match a.iter().position(|x| x == "--previa").filter(|i| i + 1 < a.len()) {
        Some(i) => { let v = a.remove(i + 1); a.remove(i); Some(v) }
        None => None,
    };
    let so_plano = a.iter().position(|x| x == "--cores").map(|i| a.remove(i)).is_some();
    let cor = match a.iter().position(|x| x == "--cor").filter(|i| i + 1 < a.len()) {
        Some(i) => { let v = a.remove(i + 1); a.remove(i); Some(v) }
        None => None,
    };
    ensure!(a.len() == 4, "use: op desenhar-imagem ARQUIVO X Y LARGURA");
    let arquivo = std::path::PathBuf::from(&a[0]);
    ensure!(arquivo.is_file(), "não achei a imagem {}", arquivo.display());
    let (x, y, largura): (f64, f64, f64) = (a[1].parse().context("X inválido")?, a[2].parse().context("Y inválido")?, a[3].parse().context("LARGURA inválida")?);
    ensure!((120.0..=4000.0).contains(&largura), "LARGURA entre 120 e 4000 pixels");
    let arq = arquivo.to_string_lossy().to_string();
    let tam = format!("{}x", largura.round() as i64);
    let mut tons = pgm(&[&arq, "-auto-orient", "-resize", &tam, "-colorspace", "Gray", "-contrast-stretch", "1%x1%", "-gamma", "1.15", "-blur", "0x0.8", "-depth", "8"])?;
    tons.foco = !inteiro;
    if so_plano || cor.is_some() {
        return colorido(r, &arq, &tam, x, y, &tons, so_plano, cor, previa, ritmo);
    }
    let bordas = pgm(&[&arq, "-auto-orient", "-resize", &tam, "-colorspace", "Gray", "-canny", "0x1+6%+16%", "-depth", "8"])?;
    if previa.is_none() && (tons.a as f64 + y) >= r.altura as f64 || (tons.l as f64 + x) >= r.largura as f64 {
        bail!("a imagem ficaria com {}x{} e não cabe a partir de ({x:.0}, {y:.0}) numa tela de {}x{}; diminua a LARGURA", tons.l, tons.a, r.largura, r.altura);
    }
    let mut caminhos: Vec<Caminho> = contornos(&bordas).into_iter().filter(|c| tons.peso(c[c.len() / 2].0, c[c.len() / 2].1) > 0.3).collect();
    let n_contorno = caminhos.len();
    if !so_contorno {
        // Do tom mais claro ao mais escuro: cada camada cobre uns 28% do papel, e os limiares
        // são os tons em que a soma das camadas iguala o escuro da foto.
        for (i, (ang, lim)) in [(45.0, 0.13), (135.0, 0.35), (20.0, 0.52), (100.0, 0.65), (62.0, 0.74), (150.0, 0.81), (5.0, 0.86), (80.0, 0.90), (35.0, 0.94)].into_iter().enumerate() {
            hachura(&tons, ang, 3.2, lim, i as f64 * 7.3, &mut caminhos);
        }
    }
    let max = (tons.l as f64 - 1.0, tons.a as f64 - 1.0);
    for c in caminhos.iter_mut() {
        for p in c.iter_mut() {
            *p = (x + p.0.clamp(0.0, max.0), y + p.1.clamp(0.0, max.1));
        }
    }
    if let Some(arq) = previa {
        let mut svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}'><rect width='100%' height='100%' fill='white'/><g fill='none' stroke='#3c3c40' stroke-opacity='0.85' stroke-width='0.9' stroke-linecap='round'>", tons.l, tons.a);
        for c in &caminhos {
            let pts: Vec<String> = c.iter().map(|(px, py)| format!("{:.1},{:.1}", px - x, py - y)).collect();
            svg.push_str(&format!("<polyline points='{}'/>", pts.join(" ")));
        }
        svg.push_str("</g></svg>");
        std::fs::write(&arq, svg)?;
        return Ok(json!({ "ok": true, "previa": arq, "tracos": caminhos.len(), "contornos": n_contorno, "largura": tons.l, "altura": tons.a }));
    }
    let t = std::time::Instant::now();
    let feitos = crate::letra::executar(r, caminhos, ritmo.clamp(0.02, 20.0))?;
    Ok(json!({ "ok": true, "tracos": feitos, "contornos": n_contorno, "largura": tons.l, "altura": tons.a, "ms": t.elapsed().as_millis() as u64 }))
}
