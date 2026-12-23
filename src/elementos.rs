//! Consulta somente leitura do AT-SPI2. O PID vem do Hyprland, pois um aplicativo
//! em segundo plano pode continuar anunciando uma janela ativa no barramento.
//!
//! No Wayland, `Screen` pode repetir `Window` ou devolver zeros. Preservamos as
//! respostas brutas e comparamos a origem e o tamanho com os do compositor.
//! Se as unidades divergirem, não há como inferir a escala do conteúdo da página
//! apenas pela moldura. Nesse caso, não use as caixas para clicar.

use crate::hypr::{Janela, Monitor};
use anyhow::{Context, Result, ensure};
use atspi::proxy::accessible::{AccessibleProxy, ObjectRefExt};
use atspi::proxy::{bus::BusProxy, component::ComponentProxy};
use atspi::zbus::{self, Connection, fdo::DBusProxy, proxy::CacheProperties};
use atspi::{CoordType, ObjectRefOwned, Role, State, StateSet};
use futures_util::{StreamExt, stream};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashSet;
use std::time::Duration;
use tokio::time::{Instant, timeout, timeout_at};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const TOTAL: Duration = Duration::from_millis(400);
const POR_CHAMADA: Duration = Duration::from_millis(60);
const PROFUNDIDADE: usize = 32;
const MAX_NOS: usize = 2048;
const PARALELISMO: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Caixa {
    pub x: i64,
    pub y: i64,
    pub largura: i64,
    pub altura: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sistema {
    Tela,
    Janela,
    Nenhum,
}

#[derive(Debug, Serialize)]
pub struct Elemento {
    pub papel: &'static str,
    pub nome: String,
    pub descricao: String,
    pub focado: bool,
    pub habilitado: bool,
    pub marcado: bool,
    pub selecionado: bool,
    pub tela: Option<Caixa>,
    pub janela: Option<Caixa>,
    pub confiavel: Sistema,
    /// Profundidade na árvore: a barra de abas do navegador fica acima do conteúdo da página.
    pub nivel: usize,
    /// Referência do objeto no barramento, para acionar sem coordenadas.
    #[serde(skip)]
    pub no: Option<ObjectRefOwned>,
}

/// A leitura pode ser parcial por limite de tempo, profundidade, quantidade
/// ou falha em um ramo. Nesse caso, um nome aparentemente único pode se repetir.
#[derive(Debug, Serialize)]
pub struct Leitura {
    pub endereco: String,
    pub classe: String,
    pub posicao: [i64; 2],
    pub tamanho_hypr: [i64; 2],
    pub tamanho_atspi: Option<[i64; 2]>,
    pub parcial: bool,
    pub elementos: Vec<Elemento>,
}

pub fn normalizar_papel(papel: Role, estados: StateSet) -> Option<&'static str> {
    use Role::*;
    Some(match papel {
        Button | ToggleButton | PushButtonMenu => "botao",
        Link => "link",
        Entry | PasswordText | Autocomplete | Editbar => "campo",
        Text if estados.intersects(State::Editable | State::Focusable) => "campo",
        PageTab => "aba",
        Menu | MenuItem | CheckMenuItem | RadioMenuItem | TearoffMenuItem => "menu",
        CheckBox => "caixa",
        RadioButton => "radio",
        ComboBox => "combo",
        Slider | Dial => "deslizante",
        SpinButton => "numero",
        ListItem | TreeItem | TableCell if estados.intersects(State::Focusable | State::Selectable) => "item",
        _ => return None,
    })
}

fn normalizar(s: &str) -> String {
    s.trim().nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

/// Menor é melhor. Sem filtro, mantém a ordem da árvore.
pub fn casar_filtro(nome: &str, filtro: Option<&str>) -> Option<u8> {
    let busca = normalizar(filtro.unwrap_or_default());
    if busca.is_empty() {
        return Some(0);
    }
    let nome = normalizar(nome);
    if nome == busca {
        Some(0)
    } else if nome.starts_with(&busca) {
        Some(1)
    } else if nome.contains(&busca) {
        Some(2)
    } else {
        None
    }
}

impl Caixa {
    fn tamanho(self) -> [i64; 2] {
        [self.largura, self.altura]
    }

    fn centro(self) -> Option<(i64, i64)> {
        if self.largura <= 0 || self.altura <= 0 || self.x == i32::MIN as i64 || self.y == i32::MIN as i64 {
            return None;
        }
        Some((self.x.checked_add(self.largura / 2)?, self.y.checked_add(self.altura / 2)?))
    }

    fn dentro(self, [x, y]: [i64; 2], [l, a]: [i64; 2]) -> bool {
        self.centro().is_some_and(|(cx, cy)| {
            (x..x.saturating_add(l)).contains(&cx) && (y..y.saturating_add(a)).contains(&cy)
        })
    }
}

/// Centro em pixels lógicos do monitor, como em `op clicar`. Passe `Janela.at`
/// e `[referencia.x, referencia.y]`. Para uma caixa de tela, use [0, 0] como
/// origem da janela. Confira o sistema confiável e os limites antes de agir.
pub fn ponto_de_clique(caixa: Caixa, at: [i64; 2], monitor: [i64; 2]) -> Option<(i64, i64)> {
    let (x, y) = caixa.centro()?;
    Some((x.checked_add(at[0])?.checked_sub(monitor[0])?, y.checked_add(at[1])?.checked_sub(monitor[1])?))
}

#[derive(Clone, Copy, Default)]
struct Caixas {
    tela: Option<Caixa>,
    janela: Option<Caixa>,
}

impl Caixas {
    fn tamanho(self) -> Option<[i64; 2]> {
        [self.janela, self.tela].into_iter().flatten().find(|c| c.centro().is_some()).map(Caixa::tamanho)
    }

    /// `None` descarta o nó. `Nenhum` preserva o nome e a geometria para diagnóstico.
    fn sistema(self, alvo: &Janela, moldura: Caixas) -> Option<Sistema> {
        let tamanho = moldura.tamanho().unwrap_or(alvo.size);
        let relativa = self.janela.filter(|c| c.centro().is_some());
        if let Some(c) = relativa {
            if !c.dentro([0, 0], tamanho) {
                return None;
            }
            if tamanho != alvo.size {
                return Some(Sistema::Nenhum);
            }
            // Screen só é global se a translação for a mesma da janela.
            if let Some(t) = self.tela
                && (t.x, t.y) != (0, 0)
                && t != c
                && t.tamanho() == c.tamanho()
                && [t.x - c.x, t.y - c.y] == alvo.at
            {
                return Some(Sistema::Tela);
            }
            // Uma origem zerada nos dois sistemas pode ser uma posição real
            // no canto ou uma resposta fictícia. Não arrisque o clique.
            if (c.x, c.y) == (0, 0) {
                return Some(Sistema::Nenhum);
            }
            return Some(Sistema::Janela);
        }
        // Sem Window, só aceite Screen se a própria moldura confirmar a origem.
        let t = self.tela?;
        if !t.dentro(alvo.at, alvo.size) || (t.x, t.y) == (0, 0) {
            return None;
        }
        Some(if moldura.tela.is_some_and(|m| [m.x, m.y] == alvo.at && m.tamanho() == alvo.size) {
            Sistema::Tela
        } else {
            Sistema::Nenhum
        })
    }
}

async fn chamada<T, E: Into<anyhow::Error>>(f: impl Future<Output = Result<T, E>>) -> Result<T> {
    timeout(POR_CHAMADA, f).await.context("tempo esgotado na consulta")?.map_err(Into::into)
}

// A consulta síncrona de hypr.rs não tem prazo. Aqui o processo também deve
// terminar quando o tempo total se esgota, mesmo se o compositor travar.
async fn consultar_hypr<T: DeserializeOwned>(consulta: &str) -> Result<T> {
    let saida =
        chamada(tokio::process::Command::new("hyprctl").args(["-j", consulta]).kill_on_drop(true).output())
            .await
            .with_context(|| format!("não consegui consultar {consulta} no Hyprland"))?;
    ensure!(saida.status.success(), "o Hyprland recusou a consulta {consulta}");
    serde_json::from_slice(&saida.stdout)
        .with_context(|| format!("resposta ausente ou inválida de {consulta}"))
}

impl Elemento {
    /// Converte apenas a caixa considerada confiável. O chamador ainda precisa
    /// validar o foco, o estado habilitado e os limites do monitor escolhido.
    pub fn ponto_no_monitor(&self, at: [i64; 2], monitor: [i64; 2]) -> Option<(i64, i64)> {
        match self.confiavel {
            Sistema::Janela => ponto_de_clique(self.janela?, at, monitor),
            Sistema::Tela => ponto_de_clique(self.tela?, [0, 0], monitor),
            Sistema::Nenhum => None,
        }
    }

    fn em_algum_monitor(&self, at: [i64; 2], monitores: &[Monitor]) -> bool {
        // Com escala desconhecida, só podemos testar os limites da moldura AT-SPI.
        self.confiavel == Sistema::Nenhum
            || monitores.iter().any(|m| {
                let (l, a) = m.logico();
                self.ponto_no_monitor(at, [m.x, m.y])
                    .is_some_and(|(x, y)| (0..l).contains(&x) && (0..a).contains(&y))
            })
    }
}

async fn conectar() -> Result<Connection> {
    let endereco = match std::env::var("AT_SPI_BUS_ADDRESS") {
        Ok(s) if !s.is_empty() => s,
        _ => {
            let sessao = chamada(Connection::session()).await?;
            let barramento = chamada(BusProxy::new(&sessao)).await?;
            chamada(barramento.get_address()).await?
        }
    };
    chamada(zbus::connection::Builder::address(endereco.as_str())?.build()).await
}

async fn caixas(con: &Connection, no: &ObjectRefOwned) -> Result<Caixas> {
    let componente = ComponentProxy::builder(con)
        .destination(no.name_as_str().context("nó sem aplicativo")?)?
        .path(no.path())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let ler = async |tipo| {
        let (x, y, l, a) = chamada(componente.get_extents(tipo)).await.ok()?;
        Some(Caixa { x: x.into(), y: y.into(), largura: l.into(), altura: a.into() })
    };
    let (tela, janela) = tokio::join!(ler(CoordType::Screen), ler(CoordType::Window));
    ensure!(tela.is_some() || janela.is_some(), "componente sem geometria");
    Ok(Caixas { tela, janela })
}

fn visivel(estados: StateSet) -> bool {
    estados.contains(State::Showing | State::Visible)
        && !estados.intersects(State::Defunct | State::Iconified)
}

async fn localizar(con: &Connection, alvo: &Janela) -> Result<ObjectRefOwned> {
    let pid = u32::try_from(alvo.pid).context("PID inválido na janela ativa")?;
    ensure!(pid > 0, "janela ativa sem PID");
    let registro = AccessibleProxy::builder(con)
        .destination("org.a11y.atspi.Registry")?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let apps = chamada(registro.get_children()).await.context("não consegui ler o registro AT-SPI")?;
    let dbus = chamada(DBusProxy::new(con)).await?;
    let mut candidatas = Vec::new();
    // Janelas do processo que não casaram por foco nem título (janela em segundo plano).
    let mut outras = Vec::new();
    for app in apps {
        let Some(nome) = app.name() else { continue };
        if chamada(dbus.get_connection_unix_process_id(nome.clone().into())).await.ok() != Some(pid) {
            continue;
        }
        let raiz = app.as_accessible_proxy(con).await?;
        for no in chamada(raiz.get_children()).await? {
            let janela = no.as_accessible_proxy(con).await?;
            let (estados, papel) = tokio::join!(chamada(janela.get_state()), chamada(janela.get_role()));
            let Ok(estados) = estados else { continue };
            if !matches!(papel, Ok(Role::Window | Role::Frame | Role::Dialog | Role::Alert)) {
                continue;
            }
            let ativa = estados.intersects(State::Active | State::Focused);
            let nome_janela = chamada(janela.name()).await.unwrap_or_default();
            let titulo = !alvo.title.is_empty()
                && !nome_janela.is_empty()
                && (nome_janela == alvo.title || nome_janela.starts_with(&alvo.title) || alvo.title.starts_with(&nome_janela));
            if titulo || (ativa && visivel(estados)) {
                // No Chromium o menu de contexto é uma moldura ativa sem nome; janela inteira tem nome.
                candidatas.push(((ativa, titulo), no, matches!(papel, Ok(Role::Frame)) && !nome_janela.is_empty()));
            } else {
                outras.push(no);
            }
        }
    }
    // Sem casamento, mas o processo só tem uma janela: é ela.
    if candidatas.is_empty() && outras.len() == 1 {
        candidatas.push(((false, false), outras.remove(0), true));
    }
    // Sem casamento, mas o processo só tem uma janela: é ela.
    if candidatas.is_empty() && outras.len() == 1 {
        candidatas.push(((false, false), outras.remove(0), true));
    }
    candidatas.sort_by_key(|(prioridade, _, _)| *prioridade);
    let (melhor, janela, moldura) = candidatas.pop().with_context(|| {
        format!(
            "não encontrei a janela ativa de {} (PID {}) no AT-SPI. Verifique a acessibilidade do aplicativo",
            alvo.class, alvo.pid
        )
    })?;
    ensure!(
        candidatas.last().is_none_or(|(p, _, _)| *p != melhor),
        "mais de uma janela AT-SPI corresponde ao foco"
    );
    ensure!(
        // Menu de contexto, lista suspensa ou diálogo do próprio navegador: é uma janelinha
        // ativa sem o título da principal, e é nela que o clique e o Enter caem. Só há
        // conflito de verdade quando a ativa é outra janela inteira.
        melhor != (true, false) || !moldura || !candidatas.iter().any(|((_, titulo), _, _)| *titulo),
        "o foco do AT-SPI e o título do Hyprland apontam para janelas diferentes"
    );
    Ok(janela)
}

#[derive(Default)]
struct Visita {
    filhos: Vec<ObjectRefOwned>,
    elemento: Option<(u8, Elemento)>,
    parcial: bool,
}

#[derive(Default)]
struct Busca {
    encontrados: Vec<(u8, Elemento)>,
    parcial: bool,
}

impl Busca {
    fn ordenar(mut self, limite: usize) -> Vec<Elemento> {
        self.encontrados.sort_by_key(|(ordem, _)| *ordem);
        self.encontrados.into_iter().take(limite).map(|(_, e)| e).collect()
    }
}

struct Consulta<'a> {
    con: &'a Connection,
    alvo: &'a Janela,
    moldura: Caixas,
    monitores: &'a [Monitor],
    filtro: Option<&'a str>,
}

impl Consulta<'_> {
    fn dentro_em_pixels_fisicos(&self, caixas: Caixas) -> bool {
        let escala = self.monitores.iter().map(|m| m.scale).fold(1.0f64, f64::max);
        if escala <= 1.0 {
            return false;
        }
        let tamanho = self.moldura.tamanho().unwrap_or(self.alvo.size);
        let fisico = [(tamanho[0] as f64 * escala).ceil() as i64 + 2, (tamanho[1] as f64 * escala).ceil() as i64 + 2];
        caixas.janela.is_some_and(|c| c.centro().is_some() && c.dentro([0, 0], fisico))
    }

    async fn elemento(
        &self,
        no: &ObjectRefOwned,
        obj: &AccessibleProxy<'_>,
        estados: StateSet,
        papel: Role,
    ) -> Result<Option<(u8, Elemento)>> {
        let Some(papel) = normalizar_papel(papel, estados) else { return Ok(None) };
        let nome = chamada(obj.name()).await?;
        let Some(ordem) = casar_filtro(&nome, self.filtro) else { return Ok(None) };
        let (caixas, descricao) = tokio::join!(caixas(self.con, no), chamada(obj.description()));
        let caixas = caixas?;
        let confiavel = match caixas.sistema(self.alvo, self.moldura) {
            Some(c) => c,
            // Em monitor com escala (1,5 no notebook), o documento devolve pixels físicos: a
            // metade de baixo e a da direita da página caíam "fora da janela" e sumiam, e o
            // `acionar` não achava o que estava na tela. O elemento fica, sem ponto de clique.
            None if self.dentro_em_pixels_fisicos(caixas) => Sistema::Nenhum,
            None => return Ok(None),
        };
        Ok(Some((
            ordem,
            Elemento {
                papel,
                nome,
                descricao: descricao.unwrap_or_default(),
                focado: estados.contains(State::Focused),
                habilitado: estados.contains(State::Enabled),
                marcado: estados.intersects(State::Checked | State::Pressed),
                selecionado: estados.contains(State::Selected),
                tela: caixas.tela,
                janela: caixas.janela,
                confiavel,
                nivel: 0,
                no: Some(no.clone()),
            },
        )))
    }

    async fn visitar(&self, no: ObjectRefOwned) -> Result<Visita> {
        let obj = no.as_accessible_proxy(self.con).await?;
        let estados = chamada(obj.get_state()).await?;
        if !visivel(estados) {
            return Ok(Visita::default());
        }
        let (papel, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_children()));
        // Janelas auxiliares têm sua própria origem em coordenadas Window.
        let elemento = match papel {
            Ok(Role::Frame | Role::Window | Role::Dialog) => return Ok(Visita::default()),
            Ok(p) => self.elemento(&no, &obj, estados, p).await,
            Err(e) => Err(e),
        };
        Ok(Visita {
            parcial: filhos.is_err() || elemento.is_err(),
            filhos: filhos.unwrap_or_default(),
            elemento: elemento.unwrap_or_default(),
        })
    }

    async fn percorrer(&self, raiz: ObjectRefOwned, limite: usize, busca: &mut Busca) -> Result<()> {
        let mut nivel = chamada(raiz.as_accessible_proxy(self.con).await?.get_children()).await?;
        let mut vistos = HashSet::from([raiz]);
        for profundidade in 0..PROFUNDIDADE {
            if nivel.is_empty() {
                return Ok(());
            }
            // A busca em largura evita gastar todo o prazo em um único ramo da página.
            let restantes = MAX_NOS - vistos.len();
            busca.parcial |= nivel.len() > restantes;
            let nos =
                nivel.into_iter().take(restantes).filter(|no| !no.is_null() && vistos.insert(no.clone()));
            let mut consultas = stream::iter(nos.map(|no| self.visitar(no))).buffered(PARALELISMO);
            nivel = Vec::new();
            while let Some(resposta) = consultas.next().await {
                let Ok(visita) = resposta else {
                    busca.parcial = true;
                    continue;
                };
                let vagas = MAX_NOS - nivel.len();
                busca.parcial |= visita.parcial || visita.filhos.len() > vagas;
                nivel.extend(visita.filhos.into_iter().take(vagas));
                if let Some((ordem, mut elemento)) = visita.elemento
                    && elemento.em_algum_monitor(self.alvo.at, self.monitores)
                {
                    elemento.nivel = profundidade;
                    busca.encontrados.push((ordem, elemento));
                    // Com filtro, um nome exato ainda pode aparecer depois de um prefixo.
                    if self.filtro.is_none() && busca.encontrados.len() >= limite {
                        busca.parcial = true;
                        return Ok(());
                    }
                }
            }
        }
        busca.parcial |= !nivel.is_empty();
        Ok(())
    }
}

async fn ler(
    con: &Connection,
    alvo: &Janela,
    monitores: &[Monitor],
    filtro: Option<&str>,
    limite: usize,
    fim: Instant,
) -> Result<Leitura> {
    let raiz = localizar(con, alvo).await?;
    let moldura = caixas(con, &raiz).await.unwrap_or_default();
    let consulta =
        Consulta { con, alvo, moldura, monitores, filtro: filtro.filter(|s| !s.trim().is_empty()) };
    let mut busca = Busca::default();
    match timeout_at(fim, consulta.percorrer(raiz, limite, &mut busca)).await {
        Ok(r) => r?,
        Err(_) => busca.parcial = true,
    }
    Ok(Leitura {
        endereco: alvo.address.clone(),
        classe: alvo.class.clone(),
        posicao: alvo.at,
        tamanho_hypr: alvo.size,
        tamanho_atspi: moldura.tamanho(),
        parcial: busca.parcial || busca.encontrados.len() > limite,
        elementos: busca.ordenar(limite),
    })
}

/// Lê a janela ativa ou, com `endereco`, qualquer janela mapeada (mesmo sem foco).
async fn ler_alvo(endereco: Option<&str>, filtro: Option<&str>, limite: usize, fim: Instant) -> Result<(Connection, Leitura)> {
    let (ativa, janelas, monitores, con) = tokio::try_join!(
        consultar_hypr::<Janela>("activewindow"),
        consultar_hypr::<Vec<Janela>>("clients"),
        consultar_hypr::<Vec<Monitor>>("monitors"),
        async { conectar().await.context("não consegui conectar ao barramento de acessibilidade AT-SPI") }
    )?;
    let alvo = match endereco {
        Some(e) => janelas.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
        None => ativa,
    };
    ensure!(alvo.mapped, "a janela não está mapeada");
    ensure!(!monitores.is_empty(), "nenhum monitor ativo no Hyprland");
    let leitura = ler(&con, &alvo, &monitores, filtro, limite, fim - Duration::from_millis(25)).await?;
    let atuais: Vec<Janela> = consultar_hypr("clients").await?;
    ensure!(
        atuais.iter().any(|a| a.address == alvo.address && a.pid == alvo.pid && a.at == alvo.at && a.size == alvo.size),
        "a janela mudou durante a leitura"
    );
    Ok((con, leitura))
}

fn executar<T>(prazo: Duration, f: impl AsyncFnOnce(Instant) -> Result<T>) -> Result<T> {
    ensure!(tokio::runtime::Handle::try_current().is_err(), "chame a consulta síncrona fora do executor Tokio");
    let fim = Instant::now() + prazo;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        timeout_at(fim, f(fim)).await.context("tempo esgotado durante a leitura da janela")?
    })
}

/// Inclui os dados da janela e a indicação de leitura parcial para diagnóstico.
pub fn observar(filtro: Option<&str>, limite: usize) -> Result<Leitura> {
    observar_janela(None, filtro, limite)
}

pub fn observar_janela(endereco: Option<&str>, filtro: Option<&str>, limite: usize) -> Result<Leitura> {
    executar(TOTAL, async |fim| Ok(ler_alvo(endereco, filtro, limite, fim).await?.1))
}

/// Aciona (ação padrão do AT-SPI, sem ponteiro nem coordenadas) o elemento cujo nome casa
/// com `filtro`, opcionalmente restrito a um papel. Recusa se houver empate.
pub fn acionar(endereco: Option<&str>, filtro: &str, papel: Option<&str>) -> Result<Elemento> {
    executar(TOTAL + Duration::from_millis(300), async |fim| {
        let (con, leitura) = ler_alvo(endereco, Some(filtro), 64, fim - Duration::from_millis(300)).await?;
        let mut candidatos: Vec<Elemento> = leitura
            .elementos
            .into_iter()
            .filter(|e| e.habilitado && papel.is_none_or(|p| e.papel == p))
            .collect();
        ensure!(!candidatos.is_empty(), "não achei \"{filtro}\" na janela");
        let melhor = casar_filtro(&candidatos[0].nome, Some(filtro));
        let empatados: Vec<&str> =
            candidatos.iter().filter(|e| casar_filtro(&e.nome, Some(filtro)) == melhor).map(|e| e.nome.as_str()).collect();
        ensure!(empatados.len() == 1, "há mais de um candidato: {}", empatados.join(" | "));
        let escolhido = candidatos.remove(0);
        // Um trecho do nome também pode ter selecionado o botão de envio.
        if escolhido.papel != "campo" {
            crate::envio::barrar_botao(&escolhido.nome)?;
        }
        let no = escolhido.no.clone().context("elemento sem referência")?;
        let nome: zbus::names::BusName = no.name().context("elemento sem dono no barramento")?.clone().into();
        let acao = chamada(
            atspi::proxy::action::ActionProxy::builder(&con)
                .destination(nome)?
                .path(no.path())?
                .cache_properties(CacheProperties::No)
                .build(),
        )
        .await?;
        ensure!(chamada(acao.do_action(0)).await?, "o aplicativo recusou a ação em \"{}\"", escolhido.nome);
        Ok(escolhido)
    })
}

/// Retorna até `limite` controles. A busca é limitada e pode ser parcial.
/// Para decidir se é seguro agir sobre o resultado, consulte [observar].
pub fn elementos(filtro: Option<&str>, limite: usize) -> Result<Vec<Elemento>> {
    if limite == 0 {
        return Ok(Vec::new());
    }
    Ok(observar(filtro, limite)?.elementos)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn alvo() -> Janela {
        Janela {
            address: "0x1".into(),
            class: "teste".into(),
            title: "janela".into(),
            pid: 10,
            at: [200, 100],
            size: [800, 600],
            workspace: crate::hypr::Espaco { id: 1, name: "1".into() },
            floating: false,
            hidden: false,
            mapped: true,
            foco: 0,
        }
    }

    fn caixa(x: i64, y: i64) -> Caixa {
        Caixa { x, y, largura: 41, altura: 23 }
    }

    #[test]
    fn distingue_controles_de_texto_estatico() {
        for (papel, nome) in [
            (Role::Button, "botao"),
            (Role::ToggleButton, "botao"),
            (Role::Link, "link"),
            (Role::Entry, "campo"),
            (Role::PasswordText, "campo"),
            (Role::PageTab, "aba"),
            (Role::MenuItem, "menu"),
            (Role::CheckBox, "caixa"),
        ] {
            assert_eq!(normalizar_papel(papel, StateSet::empty()), Some(nome));
        }
        assert_eq!(normalizar_papel(Role::Text, StateSet::new(State::Editable)), Some("campo"));
        assert_eq!(normalizar_papel(Role::Text, StateSet::empty()), None);
        assert_eq!(normalizar_papel(Role::Label, StateSet::empty()), None);
    }

    #[test]
    fn filtro_ignora_caixa_acentos_e_marcas_combinantes() {
        let busca = Some("  AÇÃO  ");
        assert_eq!(casar_filtro("ac\u{327}a\u{303}o", busca), Some(0));
        assert_eq!(casar_filtro("Ação rápida", busca), Some(1));
        assert_eq!(casar_filtro("Configuração", busca), Some(2));
        assert_eq!(casar_filtro("Salvar", busca), None);
        assert_eq!(casar_filtro("", None), Some(0));
        assert_eq!(casar_filtro("Êxito", Some("  ")), Some(0));
    }

    fn botao(nome: &str) -> Elemento {
        Elemento {
            papel: "botao",
            nome: nome.into(),
            descricao: String::new(),
            focado: false,
            habilitado: true,
            marcado: false,
            selecionado: false,
            tela: Some(caixa(210, 120)),
            janela: Some(caixa(10, 20)),
            confiavel: Sistema::Janela,
            nivel: 0,
            no: None,
        }
    }

    #[test]
    fn aplica_limite_depois_de_ordenar() {
        let mut busca = Busca::default();
        for nome in ["Reenviar", "Enviar agora", "Enviar"] {
            let e = botao(nome);
            busca.encontrados.push((casar_filtro(nome, Some("enviar")).unwrap(), e));
        }
        let nomes: Vec<_> = busca.ordenar(2).into_iter().map(|e| e.nome).collect();
        assert_eq!(nomes, ["Enviar", "Enviar agora"]);
    }

    #[test]
    fn centro_desconta_origem_do_monitor_uma_vez() {
        assert_eq!(ponto_de_clique(caixa(10, 20), [2577, 734], [2560, 698]), Some((47, 67)));
        assert_eq!(ponto_de_clique(caixa(10, 20), [-1800, -100], [-1920, -120]), Some((150, 51)));
        assert_eq!(ponto_de_clique(caixa(2587, 754), [0, 0], [2560, 698]), Some((47, 67)));
        assert_eq!(ponto_de_clique(caixa(i64::MAX, 1), [0, 0], [0, 0]), None);
        assert_eq!(ponto_de_clique(Caixa { largura: 0, ..caixa(1, 1) }, [0, 0], [0, 0]), None);
    }

    #[test]
    fn wayland_prefere_janela_quando_tela_repete_ou_zera() {
        let mut c = Caixas { tela: Some(caixa(210, 120)), janela: Some(caixa(10, 20)) };
        assert_eq!(c.sistema(&alvo(), Caixas::default()), Some(Sistema::Tela));
        for tela in [c.janela, Some(caixa(0, 0)), None] {
            c.tela = tela;
            assert_eq!(c.sistema(&alvo(), Caixas::default()), Some(Sistema::Janela));
        }
        let moldura =
            Caixas { janela: Some(Caixa { largura: 1200, altura: 900, ..caixa(0, 0) }), tela: None };
        assert_eq!(c.sistema(&alvo(), moldura), Some(Sistema::Nenhum));
    }

    #[test]
    fn descarta_nos_ocultos_e_centros_fora_da_janela() {
        let estados = StateSet::new(State::Showing | State::Visible);
        assert!(visivel(estados));
        assert!(!visivel(StateSet::new(State::Visible)));
        assert!(!visivel(StateSet::new(State::Showing | State::Visible | State::Defunct)));
        for janela in [caixa(-21, 10), caixa(780, 10), caixa(10, 589), caixa(i32::MIN as i64, 30)] {
            let c = Caixas { tela: None, janela: Some(janela) };
            assert_eq!(c.sistema(&alvo(), Caixas::default()), None);
        }
    }

    #[test]
    fn tela_sem_janela_precisa_de_moldura_confirmada() {
        let c = Caixas { tela: Some(caixa(210, 120)), janela: None };
        let moldura =
            Caixas { tela: Some(Caixa { x: 200, y: 100, largura: 800, altura: 600 }), janela: None };
        assert_eq!(c.sistema(&alvo(), moldura), Some(Sistema::Tela));
        assert_eq!(c.sistema(&alvo(), Caixas::default()), Some(Sistema::Nenhum));
        let zeros = Caixas { tela: Some(caixa(0, 0)), janela: Some(caixa(0, 0)) };
        assert_eq!(zeros.sistema(&alvo(), moldura), Some(Sistema::Nenhum));
    }

    #[test]
    fn confere_monitor_logico_e_recusa_ponto_incerto() {
        let mut e = botao("Teste");
        let monitores = [Monitor {
            name: "teste".into(),
            x: 200,
            y: 100,
            width: 1200,
            height: 900,
            scale: 1.5,
            transform: 0,
            focused: true,
        }];
        assert!(e.em_algum_monitor(alvo().at, &monitores));
        assert!(!e.em_algum_monitor([980, 100], &monitores));
        for sistema in [Sistema::Tela, Sistema::Janela] {
            e.confiavel = sistema;
            assert_eq!(e.ponto_no_monitor(alvo().at, [200, 100]), Some((30, 31)));
        }
        e.confiavel = Sistema::Nenhum;
        assert_eq!(e.ponto_no_monitor(alvo().at, [200, 100]), None);
    }

    #[test]
    fn limite_zero_dispensa_barramento() {
        assert!(elementos(Some("teste"), 0).unwrap().is_empty());
    }
}

/// Texto de uma página do navegador, na ordem de leitura, pela árvore de acessibilidade.
/// Não usa captura de tela, ponteiro nem área de transferência, e lê a página inteira,
/// inclusive o que está fora da área visível.
pub fn texto_pagina(endereco: Option<&str>, prazo: Duration) -> Result<(String, bool)> {
    executar(prazo + Duration::from_millis(200), async |fim| {
        let fim = fim - Duration::from_millis(200);
        let (ativa, janelas, con) = tokio::try_join!(
            consultar_hypr::<Janela>("activewindow"),
            consultar_hypr::<Vec<Janela>>("clients"),
            async { conectar().await.context("não consegui conectar ao barramento de acessibilidade AT-SPI") }
        )?;
        let alvo = match endereco {
            Some(e) => janelas.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
            None => ativa,
        };
        let raiz = localizar(&con, &alvo).await?;
        // Acha o documento da aba visível; a moldura do navegador (abas, barra) fica de fora.
        let mut fila = vec![raiz];
        let mut documento = None;
        let mut vistos = 0usize;
        'fora: while !fila.is_empty() && vistos < MAX_NOS && Instant::now() < fim {
            let mut proxima = Vec::new();
            for no in fila {
                vistos += 1;
                let Ok(obj) = no.as_accessible_proxy(&con).await else { continue };
                let (papel, estados) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_state()));
                if matches!(papel, Ok(Role::DocumentWeb)) && estados.as_ref().is_ok_and(|e| e.contains(State::Showing)) {
                    documento = Some(no);
                    break 'fora;
                }
                if let Ok(f) = chamada(obj.get_children()).await {
                    proxima.extend(f.into_iter().filter(|n| !n.is_null()));
                }
            }
            fila = proxima;
        }
        let documento = documento.context("não achei o conteúdo da página (o navegador não expôs o documento)")?;
        // Em profundidade, para manter a ordem de leitura.
        let mut pilha = vec![documento];
        let mut saida = String::new();
        let mut parcial = false;
        let mut n = 0usize;
        while let Some(no) = pilha.pop() {
            if Instant::now() >= fim || n >= 12_000 {
                parcial = true;
                break;
            }
            n += 1;
            let Ok(obj) = no.as_accessible_proxy(&con).await else { continue };
            let (papel, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_children()));
            let Ok(papel) = papel else { continue };
            let filhos: Vec<_> = filhos.unwrap_or_default().into_iter().filter(|f| !f.is_null()).collect();
            let bloco = matches!(
                papel,
                Role::Paragraph | Role::Heading | Role::ListItem | Role::TableRow | Role::Section | Role::Article | Role::Form
            );
            if bloco && !saida.ends_with('\n') && !saida.is_empty() {
                saida.push('\n');
            }
            if filhos.is_empty() || matches!(papel, Role::Static) {
                if let Ok(nome) = chamada(obj.name()).await {
                    let nome = nome.trim();
                    if !nome.is_empty() {
                        if !saida.is_empty() && !saida.ends_with(['\n', ' ']) {
                            saida.push(' ');
                        }
                        saida.push_str(nome);
                    }
                }
                continue;
            }
            pilha.extend(filhos.into_iter().rev());
        }
        Ok((saida, parcial))
    })
}

/// Diagnóstico: tudo o que é editável no documento da aba visível, com papel, estados e
/// interfaces. Só metadados; não devolve o conteúdo dos campos.
pub fn campos_editaveis(endereco: Option<&str>) -> Result<Vec<serde_json::Value>> {
    executar(Duration::from_millis(3000), async |fim| {
        let fim = fim - Duration::from_millis(200);
        let (ativa, janelas, con) = tokio::try_join!(
            consultar_hypr::<Janela>("activewindow"),
            consultar_hypr::<Vec<Janela>>("clients"),
            async { conectar().await.context("não consegui conectar ao barramento de acessibilidade AT-SPI") }
        )?;
        let alvo = match endereco {
            Some(e) => janelas.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
            None => ativa,
        };
        let raiz = localizar(&con, &alvo).await?;
        let mut pilha = vec![(raiz, false)];
        let mut achados = Vec::new();
        let mut n = 0usize;
        while let Some((no, no_documento)) = pilha.pop() {
            if Instant::now() >= fim || n >= 12_000 {
                break;
            }
            n += 1;
            let Ok(obj) = no.as_accessible_proxy(&con).await else { continue };
            let (papel, estados, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_state()), chamada(obj.get_children()));
            let (Ok(papel), Ok(estados)) = (papel, estados) else { continue };
            let dentro = no_documento || matches!(papel, Role::DocumentWeb);
            if dentro && estados.contains(State::Editable) && estados.contains(State::Showing) {
                let (nome, descricao, interfaces) =
                    tokio::join!(chamada(obj.name()), chamada(obj.description()), chamada(obj.get_interfaces()));
                achados.push(serde_json::json!({
                    "papel": format!("{papel:?}"),
                    "nome": nome.unwrap_or_default(),
                    "descricao": descricao.unwrap_or_default(),
                    "focado": estados.contains(State::Focused),
                    "focavel": estados.contains(State::Focusable),
                    "multilinha": estados.contains(State::MultiLine),
                    "interfaces": interfaces.map(|i| format!("{i:?}")).unwrap_or_default(),
                    "filhos": filhos.as_ref().map(|f| f.len()).unwrap_or(0),
                }));
                // O editor é o nó editável mais alto; os filhos dele repetem o estado.
                continue;
            }
            for f in filhos.unwrap_or_default().into_iter().rev().filter(|f| !f.is_null()) {
                pilha.push((f, dentro));
            }
        }
        Ok(achados)
    })
}

/// Campos editáveis visíveis no documento da aba (o nó editável mais alto de cada um).
async fn editaveis(con: &Connection, raiz: ObjectRefOwned, fim: Instant) -> Vec<(ObjectRefOwned, String, StateSet)> {
    let mut pilha = vec![(raiz, false)];
    let mut achados = Vec::new();
    let mut n = 0usize;
    while let Some((no, no_documento)) = pilha.pop() {
        if Instant::now() >= fim || n >= 12_000 {
            break;
        }
        n += 1;
        let Ok(obj) = no.as_accessible_proxy(con).await else { continue };
        let (papel, estados, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_state()), chamada(obj.get_children()));
        let (Ok(papel), Ok(estados)) = (papel, estados) else { continue };
        let dentro = no_documento || matches!(papel, Role::DocumentWeb);
        if dentro && estados.contains(State::Editable) && estados.contains(State::Showing) && !matches!(papel, Role::PasswordText) {
            let nome = chamada(obj.name()).await.unwrap_or_default();
            achados.push((no, nome, estados));
            continue;
        }
        for f in filhos.unwrap_or_default().into_iter().rev().filter(|f| !f.is_null()) {
            pilha.push((f, dentro));
        }
    }
    achados
}

/// Conteúdo de um campo: pela interface Text; se vier com objetos embutidos (editores
/// ricos), junta o texto das folhas.
async fn conteudo(con: &Connection, no: &ObjectRefOwned) -> Result<String> {
    let texto = atspi::proxy::text::TextProxy::builder(con)
        .destination(no.name_as_str().context("nó sem aplicativo")?)?
        .path(no.path())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let direto = chamada(texto.get_text(0, -1)).await.unwrap_or_default();
    if !direto.contains('\u{FFFC}') {
        return Ok(direto);
    }
    let mut pilha = vec![no.clone()];
    let mut saida = String::new();
    let mut n = 0;
    while let Some(atual) = pilha.pop() {
        n += 1;
        if n > 6000 {
            break;
        }
        let Ok(obj) = atual.as_accessible_proxy(con).await else { continue };
        let filhos: Vec<_> = chamada(obj.get_children()).await.unwrap_or_default().into_iter().filter(|f| !f.is_null()).collect();
        if filhos.is_empty() {
            if let Ok(nome) = chamada(obj.name()).await {
                saida.push_str(&nome);
                saida.push('\n');
            }
            continue;
        }
        pilha.extend(filhos.into_iter().rev());
    }
    Ok(saida)
}

fn so_letras(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '\u{FFFC}').collect()
}

/// Foca um campo de texto da página pela acessibilidade (sem clique), cola com `colar` e
/// relê o campo para conferir que `esperado` entrou. Sem captura de tela.
pub fn colar_no_campo(
    endereco: Option<&str>,
    nome: Option<&str>,
    esperado: &str,
    colar: impl Fn(&str) -> Result<()>,
) -> Result<serde_json::Value> {
    executar(Duration::from_millis(6000), async |fim| {
        let (ativa, janelas, con) = tokio::try_join!(
            consultar_hypr::<Janela>("activewindow"),
            consultar_hypr::<Vec<Janela>>("clients"),
            async { conectar().await.context("não consegui conectar ao barramento de acessibilidade AT-SPI") }
        )?;
        let alvo = match endereco {
            Some(e) => janelas.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
            None => ativa,
        };
        let raiz = localizar(&con, &alvo).await?;
        let mut campos = editaveis(&con, raiz, Instant::now() + Duration::from_millis(1500)).await;
        ensure!(!campos.is_empty(), "não achei campo de texto nesta página; use `op ver` e clique no campo");
        if let Some(n) = nome.filter(|n| !n.trim().is_empty()) {
            campos.retain(|(_, nm, _)| casar_filtro(nm, Some(n)).is_some());
            ensure!(!campos.is_empty(), "nenhum campo com \"{n}\" no nome");
        }
        // Mais de um: fica o de várias linhas (caixa de mensagem), senão o que já tem o foco.
        if campos.len() > 1 {
            let multi: Vec<_> = campos.iter().filter(|c| c.2.contains(State::MultiLine)).cloned().collect();
            let focado: Vec<_> = campos.iter().filter(|c| c.2.contains(State::Focused)).cloned().collect();
            if multi.len() == 1 {
                campos = multi;
            } else if focado.len() == 1 {
                campos = focado;
            }
        }
        ensure!(
            campos.len() == 1,
            "há mais de um campo: {}. Diga qual pelo nome.",
            campos.iter().map(|c| format!("\"{}\"", c.1)).collect::<Vec<_>>().join(", ")
        );
        let (no, nome_campo, _) = campos.remove(0);
        let antes = conteudo(&con, &no).await.unwrap_or_default();
        let componente = ComponentProxy::builder(&con)
            .destination(no.name_as_str().context("nó sem aplicativo")?)?
            .path(no.path())?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let _ = chamada(componente.grab_focus()).await;
        let mut focado = false;
        for espera in [20u64, 40, 80, 160, 300] {
            tokio::time::sleep(Duration::from_millis(espera)).await;
            let obj = no.as_accessible_proxy(&con).await?;
            if chamada(obj.get_state()).await.is_ok_and(|e| e.contains(State::Focused)) {
                focado = true;
                break;
            }
        }
        ensure!(focado, "não consegui dar foco ao campo \"{nome_campo}\"; nada foi colado");
        colar(&alvo.address)?;
        // Relê até o texto aparecer. Não repete a colagem: efeito incerto fica incerto.
        let quer = so_letras(esperado);
        let base = so_letras(&antes);
        let mut depois = String::new();
        let mut verificado = false;
        for espera in [60u64, 120, 250, 500, 900, 1400] {
            if Instant::now() + Duration::from_millis(espera) >= fim {
                break;
            }
            tokio::time::sleep(Duration::from_millis(espera)).await;
            depois = conteudo(&con, &no).await.unwrap_or_default();
            let d = so_letras(&depois);
            if d.contains(&quer) && d.len() >= base.len() + quer.len() {
                verificado = true;
                break;
            }
        }
        Ok(serde_json::json!({
            "ok": verificado,
            "campo": nome_campo,
            "verificado": verificado,
            "caracteres": esperado.chars().count(),
            "havia_rascunho": !base.is_empty(),
            "nota": if verificado { "o texto está no campo, conferido por releitura; nada foi enviado" }
                    else { "colei, mas não consegui confirmar pela releitura: efeito incerto. Olhe a tela (`op ver`) antes de qualquer outra coisa e NÃO cole de novo." },
            "no_campo_agora": depois.chars().count(),
        }))
    })
}

// ---- Trava de envio: ler o rascunho, descobrir o campo em foco e mandar a tecla de envio ----

async fn alvo_e_conexao(endereco: Option<&str>) -> Result<(Janela, Connection)> {
    let (ativa, janelas, con) = tokio::try_join!(
        consultar_hypr::<Janela>("activewindow"),
        consultar_hypr::<Vec<Janela>>("clients"),
        async { conectar().await.context("não consegui conectar ao barramento de acessibilidade AT-SPI") }
    )?;
    let alvo = match endereco {
        Some(e) => janelas.into_iter().find(|j| j.address == e).with_context(|| format!("não há janela {e}"))?,
        None => ativa,
    };
    Ok((alvo, con))
}

/// O campo de mensagem da página: pelo nome, se dado; senão o único de várias linhas, ou
/// o que tem o foco. Empate é erro.
async fn escolher_campo(con: &Connection, alvo: &Janela, nome: Option<&str>) -> Result<(ObjectRefOwned, String, StateSet)> {
    let raiz = localizar(con, alvo).await?;
    let mut campos = editaveis(con, raiz, Instant::now() + Duration::from_millis(1500)).await;
    ensure!(!campos.is_empty(), "não achei campo de texto nesta página");
    if let Some(n) = nome.filter(|n| !n.trim().is_empty()) {
        campos.retain(|(_, nm, _)| casar_filtro(nm, Some(n)).is_some());
        ensure!(!campos.is_empty(), "nenhum campo com \"{n}\" no nome");
    }
    if campos.len() > 1 {
        let multi: Vec<_> = campos.iter().filter(|c| c.2.contains(State::MultiLine)).cloned().collect();
        let focado: Vec<_> = campos.iter().filter(|c| c.2.contains(State::Focused)).cloned().collect();
        if multi.len() == 1 {
            campos = multi;
        } else if focado.len() == 1 {
            campos = focado;
        }
    }
    ensure!(
        campos.len() == 1,
        "há mais de um campo: {}. Diga qual pelo nome.",
        campos.iter().map(|c| format!("\"{}\"", c.1)).collect::<Vec<_>>().join(", ")
    );
    Ok(campos.remove(0))
}

/// Compara textos sem depender de espaços e quebras, que o editor rearruma.
pub fn mesmo_texto(a: &str, b: &str) -> bool {
    so_letras(a) == so_letras(b)
}

pub struct Rascunho {
    pub janela: String,
    pub campo: String,
    pub texto: String,
}

/// O que está escrito no campo de mensagem, sem mexer em nada.
pub fn rascunho(endereco: Option<&str>, nome: Option<&str>) -> Result<Rascunho> {
    executar(Duration::from_millis(4000), async |_| {
        let (alvo, con) = alvo_e_conexao(endereco).await?;
        let (no, campo, _) = escolher_campo(&con, &alvo, nome).await?;
        let texto = conteudo(&con, &no).await.unwrap_or_default();
        Ok(Rascunho { janela: alvo.address, campo, texto: texto.trim().to_string() })
    })
}

/// Onde está o foco do teclado numa janela de navegador.
pub enum Foco {
    /// Na moldura do navegador (barra de endereço, busca).
    Moldura,
    /// Num campo editável da página: (nome, conteúdo, várias linhas).
    Campo(String, String, bool),
    /// Em nada editável (um botão, um item de lista) ou em lugar nenhum.
    /// `rascunho` diz se algum campo de várias linhas da página tem texto.
    Fora { rascunho: bool },
}

pub fn campo_focado(endereco: Option<&str>) -> Result<Foco> {
    executar(Duration::from_millis(3000), async |_| {
        let (alvo, con) = alvo_e_conexao(endereco).await?;
        let raiz = localizar(&con, &alvo).await?;
        // Com o foco na barra de endereço, o campo da página continua se dizendo focado
        // (medido no Brave em 21/12/2026). A moldura do navegador vem primeiro.
        if foco_na_moldura(&con, raiz.clone()).await {
            return Ok(Foco::Moldura);
        }
        let limite = Instant::now() + Duration::from_millis(1500);
        let campos = editaveis(&con, raiz, limite).await;
        let Some((no, nome, estados)) = campos.iter().find(|c| c.2.contains(State::Focused)).cloned() else {
            // Página grande demais para ler no prazo: não dá para afirmar que não há campo em
            // foco. Quem pergunta (a trava do Enter) trata o erro como "não sei" e recusa.
            ensure!(Instant::now() < limite, "a página é grande e não deu para ler todos os campos a tempo");
            let mut rascunho = false;
            for (no, _, estados) in campos.iter().filter(|c| c.2.contains(State::MultiLine)) {
                let _ = estados;
                if !conteudo(&con, no).await.unwrap_or_default().trim().is_empty() {
                    rascunho = true;
                    break;
                }
            }
            return Ok(Foco::Fora { rascunho });
        };
        let texto = conteudo(&con, &no).await.unwrap_or_default();
        Ok(Foco::Campo(nome, texto, estados.contains(State::MultiLine)))
    })
}

/// Há um campo editável com foco fora do documento da página (barra de endereço, busca do navegador)?
async fn foco_na_moldura(con: &Connection, raiz: ObjectRefOwned) -> bool {
    let mut pilha = vec![raiz];
    let mut n = 0usize;
    while let Some(no) = pilha.pop() {
        n += 1;
        if n > MAX_NOS {
            break;
        }
        let Ok(obj) = no.as_accessible_proxy(con).await else { continue };
        let (papel, estados, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_state()), chamada(obj.get_children()));
        let (Ok(papel), Ok(estados)) = (papel, estados) else { continue };
        if matches!(papel, Role::DocumentWeb) {
            continue;
        }
        if estados.contains(State::Editable) && estados.contains(State::Focused) && estados.contains(State::Showing) {
            return true;
        }
        pilha.extend(filhos.unwrap_or_default().into_iter().filter(|f| !f.is_null()));
    }
    false
}

/// Envia o que está no campo: confere que o texto ainda é `esperado`, dá o foco e chama
/// `tecla` (o Enter). Devolve se o campo mudou depois (sinal de que a mensagem saiu).
/// Nunca manda a tecla duas vezes.
/// Devolve Some(true) se o campo esvaziou, Some(false) se o texto continua lá e None se não
/// deu para reler depois do Enter (não se sabe se saiu).
pub fn enviar_campo(endereco: &str, nome: Option<&str>, esperado: &str, tecla: impl Fn(&str) -> Result<()>) -> Result<Option<bool>> {
    executar(Duration::from_millis(7000), async |fim| {
        let (alvo, con) = alvo_e_conexao(Some(endereco)).await?;
        let (no, campo, _) = escolher_campo(&con, &alvo, nome).await?;
        let agora = conteudo(&con, &no).await.unwrap_or_default();
        ensure!(mesmo_texto(&agora, esperado), "o texto do campo mudou depois da prévia; nada foi enviado");
        let componente = ComponentProxy::builder(&con)
            .destination(no.name_as_str().context("nó sem aplicativo")?)?
            .path(no.path())?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let _ = chamada(componente.grab_focus()).await;
        let mut focado = false;
        for espera in [20u64, 40, 80, 160, 300] {
            tokio::time::sleep(Duration::from_millis(espera)).await;
            let obj = no.as_accessible_proxy(&con).await?;
            if chamada(obj.get_state()).await.is_ok_and(|e| e.contains(State::Focused)) {
                focado = true;
                break;
            }
        }
        ensure!(focado, "não consegui dar foco ao campo \"{campo}\"; nada foi enviado");
        tecla(&alvo.address)?;
        let mut leu: Option<bool> = None;
        for espera in [80u64, 150, 300, 600, 1000, 1500] {
            if Instant::now() + Duration::from_millis(espera) >= fim {
                break;
            }
            tokio::time::sleep(Duration::from_millis(espera)).await;
            // O campo esvaziou: saiu. Falha de leitura não prova nada (em 22/12/2026 contava
            // como enviado); tenta de novo e, se nunca conseguir ler, o estado é desconhecido.
            match conteudo(&con, &no).await {
                Ok(d) if mesmo_texto(&d, esperado) => leu = Some(false),
                Ok(_) => return Ok(Some(true)),
                Err(_) => {}
            }
        }
        Ok(leu)
    })
}

// ---- Onde um trecho de texto aparece na tela (para o Otto apontar) ----

/// Caixa de um trecho de texto da página, em pontos lógicos relativos ao monitor:
/// (monitor, x, y, largura, altura).
///
/// Calibrado em 21/12/2026 no Brave com escala 1,5: dentro do documento, a acessibilidade
/// devolve pixels físicos relativos à janela, então divide-se pela escala do monitor. (A
/// moldura do navegador usa outra unidade e não entra aqui.) Só confere com uma escala.
pub fn caixa_de_texto(endereco: Option<&str>, trecho: &str) -> Result<(String, i64, i64, i64, i64)> {
    let quer = normalizar(trecho).split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(quer.chars().count() >= 3, "trecho curto demais para achar na página");
    executar(Duration::from_millis(3000), async |fim| {
        let fim = fim - Duration::from_millis(200);
        let (alvo, con) = alvo_e_conexao(endereco).await?;
        let monitores = consultar_hypr::<Vec<Monitor>>("monitors").await?;
        let raiz = localizar(&con, &alvo).await?;
        // Em profundidade a partir do documento visível; fica o nó mais fundo que contém o trecho.
        let mut pilha = vec![(raiz, false)];
        let mut achado: Option<ObjectRefOwned> = None;
        let mut n = 0usize;
        while let Some((no, dentro)) = pilha.pop() {
            if Instant::now() >= fim || n >= 12_000 {
                break;
            }
            n += 1;
            let Ok(obj) = no.as_accessible_proxy(&con).await else { continue };
            let (papel, estados, filhos) = tokio::join!(chamada(obj.get_role()), chamada(obj.get_state()), chamada(obj.get_children()));
            let (Ok(papel), Ok(estados)) = (papel, estados) else { continue };
            let documento = matches!(papel, Role::DocumentWeb);
            if documento && !estados.contains(State::Showing) {
                continue;
            }
            let dentro = dentro || documento;
            if dentro {
                if let Ok(nome) = chamada(obj.name()).await {
                    let nome = normalizar(&nome).split_whitespace().collect::<Vec<_>>().join(" ");
                    if nome.contains(&quer) && estados.contains(State::Showing) {
                        // Mais fundo e mais abaixo na página ganha: "a última mensagem" costuma ser a de baixo.
                        achado = Some(no.clone());
                    }
                }
            }
            for f in filhos.unwrap_or_default().into_iter().rev().filter(|f| !f.is_null()) {
                pilha.push((f, dentro));
            }
        }
        let no = achado.with_context(|| format!("não achei \"{trecho}\" no texto visível da página (use um pedaço curto, de uma linha só)"))?;
        let cx = caixas(&con, &no).await?;
        let c = cx.janela.context("o navegador não informou a posição do trecho")?;
        let m = monitores
            .iter()
            .find(|m| {
                let (l, a) = m.logico();
                (m.x..m.x + l).contains(&(alvo.at[0] + alvo.size[0] / 2)) && (m.y..m.y + a).contains(&(alvo.at[1] + alvo.size[1] / 2))
            })
            .context("a janela não está em nenhum monitor visível")?;
        let e = m.scale.max(0.1);
        let (x0, y0) = (alvo.at[0] as f64 + c.x as f64 / e, alvo.at[1] as f64 + c.y as f64 / e);
        let (x1, y1) = (x0 + c.largura as f64 / e, y0 + c.altura as f64 / e);
        // Corta no retângulo da janela; fora dele o trecho está rolado para fora da vista.
        let (jx0, jy0) = (alvo.at[0] as f64, alvo.at[1] as f64);
        let (jx1, jy1) = (jx0 + alvo.size[0] as f64, jy0 + alvo.size[1] as f64);
        let (x0, y0, x1, y1) = (x0.max(jx0), y0.max(jy0), x1.min(jx1), y1.min(jy1));
        ensure!(x1 - x0 >= 4.0 && y1 - y0 >= 4.0, "o trecho está fora da parte visível da página; role até ele antes de marcar");
        Ok((m.name.clone(), (x0 - m.x as f64).round() as i64, (y0 - m.y as f64).round() as i64, (x1 - x0).round() as i64, (y1 - y0).round() as i64))
    })
}
