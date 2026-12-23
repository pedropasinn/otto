//! The pt-BR command grammar. Frases que não casam com nada voltam como `None`
//! e seguem para o modelo; nada aqui adivinha um alvo na tela.
//!
//! Some phrasing ideas (scroll follow-ups such as "mais um pouco", browser
//! shortcut names, and "open <app>" aliases) come from Opensky's
//! `app/commands.js`, `app/shortcuts.js` and `app/phrases.json`
//! (MIT License, Copyright (c) 2026 Saad Kamal and Opensky contributors).

use crate::apps::{AppCatalog, LaunchSpec};
use crate::text::{close, close_keys, number_at, small_number, strip_filler, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceTarget {
    Number(u8),
    Next,
    Previous,
    /// The workspace that was active before this one.
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Little,
    Normal,
    Lot,
    Times(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserCmd {
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    Tab(u8),
    LastTab,
    Back,
    Forward,
    Reload,
    AddressBar,
    Find(Option<String>),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    NewWindow,
    PrivateWindow,
    CopyAddress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditCmd {
    Copy,
    Paste,
    Cut,
    Undo,
    Redo,
    SelectAll,
    CopyAll,
    DeleteWord,
    DeleteLine,
    Delete,
    DeleteAll,
    Save,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemCmd {
    VolumeUp,
    VolumeDown,
    VolumeSet(u8),
    Mute,
    BrightnessUp,
    BrightnessDown,
    BrightnessSet(u8),
    Screenshot,
    Lock,
    NightLight,
    DoNotDisturb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentCmd {
    Stop,
    Yes,
    No,
}

/// What to focus: window classes to look for, and how to start the app when
/// no window is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppTarget {
    pub label: String,
    pub classes: Vec<String>,
    pub launch: Option<LaunchSpec>,
    /// Generic Omarchy roles (terminal, browser) always open a new window.
    pub role: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    OpenApp { app: AppTarget, new_window: bool },
    FocusApp(AppTarget),
    CycleWindow { next: bool },
    FocusDirection(Direction),
    Workspace(WorkspaceTarget),
    MoveToWorkspace { number: u8, follow: bool },
    CloseWindow,
    Fullscreen,
    Maximize,
    ToggleFloating,
    Minimize,
    Browser(BrowserCmd),
    OpenSite(String),
    Scroll { up: bool, amount: Amount },
    ScrollMore,
    ScrollEdge { top: bool },
    Page { up: bool },
    Edit(EditCmd),
    Press { chord: Vec<String>, times: u8 },
    Type(String),
    System(SystemCmd),
    Agent(AgentCmd),
    Repeat,
}

/// A window that is open right now, as Hyprland reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowHint {
    pub class: String,
    pub title: String,
}

/// What the parser may consult besides the words. All of it is optional.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    pub apps: Option<&'a AppCatalog>,
    pub windows: &'a [WindowHint],
    pub browser_focused: bool,
}

/// Longer utterances are requests for the model, not commands.
const MAX_WORDS: usize = 14;

pub fn parse(input: &str, ctx: &Context<'_>) -> Option<Command> {
    let raw = tokens(input);
    if raw.is_empty() || raw.len() > MAX_WORDS + 4 {
        return None;
    }
    let words = strip_filler(raw);
    if words.len() > MAX_WORDS {
        return None;
    }
    let phrase = words.join(" ");
    if let Some(agent) = agent(&phrase) {
        return Some(Command::Agent(agent));
    }
    if let Some(cmd) = follow_up(&phrase) {
        return Some(cmd);
    }
    // "Não perturbe" is a name, every other "não" negates the command.
    if phrase.ends_with("nao perturbe") && words.len() <= 4 {
        return Some(Command::System(SystemCmd::DoNotDisturb));
    }
    if words.iter().any(|w| w == "nao" || w == "nunca") {
        return None;
    }
    if compound(&words) {
        return None;
    }
    // Typing keeps the user's own spelling, so it reads the original text.
    if let Some(cmd) = typing(input, &words) {
        return Some(cmd);
    }
    let words = canonical(&words);
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    if w.is_empty() {
        return None;
    }
    rule(&w, ctx)
}

fn agent(phrase: &str) -> Option<AgentCmd> {
    Some(match phrase {
        "para" | "pare" | "parar" | "para tudo" | "pare tudo" | "para agora" | "chega" | "stop"
        | "para para" | "interrompe" | "interromper" | "cancela tudo" | "aborta" | "abortar"
        | "pausa" | "pausar" | "espera" | "segura" => AgentCmd::Stop,
        "sim" | "sim sim" | "sim pode" | "pode" | "pode sim" | "pode ir" | "pode fazer"
        | "confirma" | "confirmo" | "confirmado" | "confirmar" | "sim confirma" | "isso"
        | "isso mesmo" | "ok" | "okay" | "certo" | "claro" | "beleza" | "positivo"
        | "manda ver" | "vai" | "vai la" | "yes" => AgentCmd::Yes,
        "nao" | "nao nao" | "nao obrigado" | "cancela" | "cancelar" | "cancele" | "nao cancela"
        | "negativo" | "deixa" | "deixa pra la" | "deixa para la" | "esquece" | "nem" | "nada"
        | "nope" => AgentCmd::No,
        _ => return None,
    })
}

fn follow_up(phrase: &str) -> Option<Command> {
    Some(match phrase {
        "mais" | "mais um pouco" | "um pouco mais" | "mais um pouquinho" | "mais pouco"
        | "mais um bocado" | "continua rolando" | "rola mais" | "rola mais um pouco" => {
            Command::ScrollMore
        }
        "de novo" | "denovo" | "outra vez" | "repete" | "repetir" | "mais uma vez" | "continua"
        | "faz de novo" | "faca de novo" | "again" => Command::Repeat,
        _ => return None,
    })
}

/// Two actions in one breath ("abre o brave e vai pro youtube") belong to
/// the model. "e" between number words ("trinta e cinco") is not a joint.
fn compound(words: &[String]) -> bool {
    words.iter().enumerate().any(|(i, w)| match w.as_str() {
        "depois" | "entao" | "tambem" | "enquanto" => true,
        "e" => {
            let num = |j: usize| words.get(j).is_some_and(|x| small_number(x).is_some());
            !(i > 0 && num(i - 1) && num(i + 1))
        }
        _ => false,
    })
}

/// Verbs, with their conjugations and frequent transcription forms.
const VERBS: &[(&str, &[&str])] = &[
    (
        "abrir",
        &[
            "abre", "abra", "abrir", "abri", "abro", "inicia", "inicie", "iniciar", "executa",
            "execute", "executar", "lanca", "lance", "lancar", "roda", "rode", "rodar", "chama",
            "chame", "chamar", "open",
        ],
    ),
    (
        "fechar",
        &[
            "fecha", "feche", "fechar", "fecho", "fechando", "encerra", "encerre", "encerrar",
            "mata", "mate", "matar", "close",
        ],
    ),
    (
        "ir",
        &[
            "vai", "va", "vamos", "ir", "ve", "troca", "troque", "trocar", "muda", "mude", "mudar",
            "alterna", "alterne", "alternar", "foca", "foque", "focar", "focaliza", "focalize",
            "mostra", "mostre", "mostrar", "entra", "entre", "entrar", "pula", "pule", "pular",
            "passa", "passe", "passar", "navega", "navegue", "navegar", "acessa", "acesse",
            "acessar", "go",
        ],
    ),
    (
        "mover",
        &[
            "manda",
            "mande",
            "mandar",
            "move",
            "mova",
            "mover",
            "joga",
            "jogue",
            "jogar",
            "leva",
            "leve",
            "levar",
            "envia",
            "envie",
            "enviar",
            "coloca",
            "coloque",
            "colocar",
            "bota",
            "bote",
            "botar",
            "transfere",
            "transfira",
            "transferir",
            "poe",
            "ponha",
        ],
    ),
    (
        "rolar",
        &[
            "rola", "role", "rolar", "rolando", "rolagem", "desliza", "deslize", "deslizar",
            "desloca", "desloque", "deslocar", "scroll", "scrolla", "scrolle",
        ],
    ),
    (
        "descer",
        &["desce", "desca", "descer", "descendo", "baixa", "baixe"],
    ),
    ("subir", &["sobe", "suba", "subir", "subindo"]),
    (
        "apertar",
        &[
            "aperta",
            "aperte",
            "apertar",
            "pressiona",
            "pressione",
            "pressionar",
            "tecla",
            "tecle",
            "teclar",
            "bate",
            "bata",
            "press",
        ],
    ),
    ("copiar", &["copia", "copie", "copiar", "copy"]),
    ("colar", &["cola", "cole", "colar", "paste"]),
    ("recortar", &["recorta", "recorte", "recortar", "cut"]),
    (
        "desfazer",
        &["desfaz", "desfaca", "desfazer", "desfiz", "undo"],
    ),
    ("refazer", &["refaz", "refaca", "refazer", "redo"]),
    (
        "selecionar",
        &[
            "seleciona",
            "selecione",
            "selecionar",
            "marca",
            "marque",
            "marcar",
        ],
    ),
    (
        "apagar",
        &[
            "apaga", "apague", "apagar", "deleta", "delete", "deletar", "exclui", "exclua",
            "excluir", "remove", "remova", "remover", "limpa", "limpe", "limpar",
        ],
    ),
    (
        "salvar",
        &[
            "salva", "salve", "salvar", "grava", "grave", "gravar", "save",
        ],
    ),
    (
        "procurar",
        &[
            "procura",
            "procure",
            "procurar",
            "busca",
            "busque",
            "buscar",
            "pesquisa",
            "pesquise",
            "pesquisar",
            "localiza",
            "localize",
            "localizar",
            "acha",
            "ache",
            "achar",
        ],
    ),
    (
        "recarregar",
        &[
            "recarrega",
            "recarregue",
            "recarregar",
            "atualiza",
            "atualize",
            "atualizar",
            "reload",
            "refresh",
        ],
    ),
    (
        "voltar",
        &[
            "volta", "volte", "voltar", "retorna", "retorne", "retornar", "back",
        ],
    ),
    ("avancar", &["avanca", "avance", "avancar", "forward"]),
    (
        "aumentar",
        &[
            "aumenta", "aumente", "aumentar", "amplia", "amplie", "ampliar",
        ],
    ),
    (
        "diminuir",
        &[
            "diminui", "diminua", "diminuir", "abaixa", "abaixe", "abaixar", "reduz", "reduza",
            "reduzir",
        ],
    ),
    ("maximizar", &["maximiza", "maximize", "maximizar"]),
    (
        "minimizar",
        &[
            "minimiza",
            "minimize",
            "minimizar",
            "esconde",
            "esconda",
            "esconder",
        ],
    ),
    (
        "travar",
        &[
            "trava", "trave", "travar", "bloqueia", "bloqueie", "bloquear", "tranca", "tranque",
            "trancar",
        ],
    ),
    (
        "tirar",
        &[
            "tira", "tire", "tirar", "faz", "faca", "fazer", "captura", "capture", "capturar",
            "printa", "printe", "printar",
        ],
    ),
    (
        "silenciar",
        &[
            "silencia",
            "silencie",
            "silenciar",
            "muta",
            "mute",
            "mutar",
            "emudece",
        ],
    ),
    ("reabrir", &["reabre", "reabra", "reabrir"]),
    (
        "flutuar",
        &[
            "flutua",
            "flutue",
            "flutuar",
            "flutuante",
            "flutuando",
            "solta",
            "solte",
            "soltar",
            "desencaixa",
        ],
    ),
];

/// Nouns the rules look for, with frequent mishearings.
const NOUNS: &[(&str, &[&str])] = &[
    ("area", &["area", "areas", "aria", "areia", "ária", "erea"]),
    ("aba", &["aba", "abas", "guia", "guias", "ava", "abinha"]),
    ("janela", &["janela", "janelas", "janelinha", "jinela"]),
    ("tela", &["tela", "telas", "tella"]),
    ("cheia", &["cheia", "xeia", "cheio", "inteira"]),
    ("pagina", &["pagina", "paginas", "pajina"]),
    ("volume", &["volume", "volumi"]),
    ("brilho", &["brilho", "brilhos", "brillo"]),
    ("workspace", &["workspace", "workspaces", "desktop"]),
    ("trabalho", &["trabalho"]),
    ("baixo", &["baixo", "abaixo", "baicho"]),
    ("cima", &["cima", "acima", "sima"]),
    ("esquerda", &["esquerda", "esquerdo", "isquerda"]),
    ("direita", &["direita", "direito"]),
    ("proxima", &["proxima", "proximo", "seguinte"]),
    ("anterior", &["anterior", "previa"]),
    (
        "print",
        &["print", "printi", "screenshot", "printscreen", "captura"],
    ),
];

const STOPWORDS: &[&str] = &[
    "o", "a", "os", "as", "de", "do", "da", "dos", "das", "no", "na", "nos", "nas", "pro", "pra",
    "pros", "pras", "para", "ao", "aos", "em", "num", "numa", "pelo", "pela", "me", "meu", "minha",
    "essa", "esse", "esta", "este", "aquela", "aquele", "seu", "sua", "la", "ate", "por",
];

/// Nouns after which "um"/"uma" is the number one ("área um", "aba um").
const NUMBERED: &[&str] = &[
    "area",
    "workspace",
    "aba",
    "trabalho",
    "tecla",
    "numero",
    "f",
    "efe",
];

type Table = Vec<(&'static str, Vec<(&'static str, String)>)>;

/// Phonetic keys of the table forms, computed once.
fn keyed(table: &'static [(&'static str, &'static [&'static str])]) -> Table {
    table
        .iter()
        .map(|(lemma, forms)| {
            (
                *lemma,
                forms
                    .iter()
                    .filter(|f| f.len() >= 4)
                    .map(|f| (*f, crate::text::phonetic(f)))
                    .collect(),
            )
        })
        .collect()
}

fn verbs_keyed() -> &'static Table {
    static T: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    T.get_or_init(|| keyed(VERBS))
}

fn nouns_keyed() -> &'static Table {
    static T: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    T.get_or_init(|| keyed(NOUNS))
}

/// Words the rules use verbatim; approximate matching must leave them alone
/// ("enter" is a key, not a slip of "encerre").
fn protected(word: &str) -> bool {
    key_name(word).is_some()
        || modifier(word).is_some()
        || SITES.iter().any(|(name, _)| *name == word)
        || matches!(
            word,
            "nova"
                | "novo"
                | "outra"
                | "outro"
                | "ultima"
                | "primeira"
                | "mais"
                | "menos"
                | "modo"
                | "zoom"
                | "topo"
                | "fim"
                | "final"
                | "inicio"
                | "seta"
                | "flecha"
                | "mudo"
                | "sem"
                | "barra"
                | "luz"
                | "filtro"
                | "fullscreen"
                | "print"
                | "isso"
                | "tudo"
                | "site"
                | "pouco"
                | "muito"
                | "vezes"
                | "ponto"
        )
}

fn lemma_exact(table: &[(&'static str, &[&str])], word: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(_, forms)| forms.contains(&word))
        .map(|(lemma, _)| *lemma)
}

/// Approximate lookup: only when exactly one lemma is close, and never for
/// words of three letters or fewer.
fn lemma_fuzzy(table: &Table, word: &str) -> Option<&'static str> {
    if word.chars().count() < 4 || word.bytes().any(|b| b.is_ascii_digit()) || protected(word) {
        return None;
    }
    let heard = crate::text::phonetic(word);
    let mut found = None;
    for (lemma, forms) in table {
        if forms
            .iter()
            .any(|(f, key)| *f == word || close_keys(&heard, key))
        {
            if found.is_some_and(|l| l != *lemma) {
                return None;
            }
            found = Some(*lemma);
        }
    }
    found
}

fn canonical(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, word) in words.iter().enumerate() {
        let w = word.as_str();
        let prev = out.last().map(String::as_str);
        if matches!(w, "um" | "uma") {
            if prev.is_some_and(|p| NUMBERED.contains(&p)) {
                out.push("1".into());
            }
            continue;
        }
        // "control a": a letter after a modifier is a key, not an article.
        if STOPWORDS.contains(&w) && !prev.is_some_and(|p| modifier(p).is_some()) {
            continue;
        }
        let mapped = if i == 0 || out.is_empty() {
            lemma_exact(VERBS, w)
                .or_else(|| lemma_exact(NOUNS, w))
                .or_else(|| lemma_fuzzy(verbs_keyed(), w))
                .or_else(|| lemma_fuzzy(nouns_keyed(), w))
        } else {
            lemma_exact(NOUNS, w).or_else(|| lemma_fuzzy(nouns_keyed(), w))
        };
        out.push(mapped.map(str::to_owned).unwrap_or_else(|| word.clone()));
    }
    // Number words become digits, multi-word numbers included.
    let mut merged = Vec::with_capacity(out.len());
    let mut i = 0;
    while i < out.len() {
        let after_numbered = merged.last().is_some_and(|p: &String| {
            NUMBERED.contains(&p.as_str()) || p == "volume" || p == "brilho" || p == "zoom"
        });
        let looks_numeric = out[i].bytes().all(|b| b.is_ascii_digit())
            || (after_numbered || out.get(i + 1).is_some_and(|n| n == "vezes" || n == "vez"));
        if looks_numeric && let Some((n, used)) = number_at(&out, i) {
            merged.push(n.to_string());
            i += used;
            continue;
        }
        merged.push(out[i].clone());
        i += 1;
    }
    merged
}

fn num(word: &str) -> Option<u32> {
    word.parse().ok()
}

fn workspace_number(word: &str) -> Option<u8> {
    small_number(word)
        .filter(|n| (1..=10).contains(n))
        .map(|n| n as u8)
}

/// "área 3", "área de trabalho 3", "workspace três", or just "3" after a verb.
fn workspace_ref(w: &[&str]) -> Option<WorkspaceTarget> {
    let rest = match w {
        ["area", "trabalho", rest @ ..] | ["area", rest @ ..] | ["workspace", rest @ ..] => rest,
        _ => return None,
    };
    let rest = rest.strip_prefix(&["numero"]).unwrap_or(rest);
    Some(match rest {
        [n] if workspace_number(n).is_some() => WorkspaceTarget::Number(workspace_number(n)?),
        ["proxima"] => WorkspaceTarget::Next,
        ["anterior"] => WorkspaceTarget::Previous,
        ["ultima"] => WorkspaceTarget::Last,
        _ => return None,
    })
}

fn workspace_phrase(w: &[&str]) -> Option<WorkspaceTarget> {
    match w {
        ["proxima", "area", ..] | ["proxima", "workspace", ..] => Some(WorkspaceTarget::Next),
        ["ultima", "area", ..] => Some(WorkspaceTarget::Last),
        // "segunda área", "terceira área de trabalho"
        [ordinal, "area", ..] => small_number(ordinal)
            .filter(|n| (1..=10).contains(n))
            .map(|n| WorkspaceTarget::Number(n as u8)),
        _ => workspace_ref(w),
    }
}

fn tab_phrase(w: &[&str]) -> Option<BrowserCmd> {
    Some(match w {
        ["nova", "aba"] | ["aba", "nova"] | ["outra", "aba"] => BrowserCmd::NewTab,
        ["proxima", "aba"] | ["aba", "proxima"] => BrowserCmd::NextTab,
        ["aba", "anterior"] => BrowserCmd::PreviousTab,
        ["ultima", "aba"] => BrowserCmd::LastTab,
        ["primeira", "aba"] => BrowserCmd::Tab(1),
        ["aba", n] => match num(n) {
            Some(n @ 1..=8) => BrowserCmd::Tab(n as u8),
            _ => return None,
        },
        _ => return None,
    })
}

fn window_phrase(w: &[&str]) -> Option<Command> {
    Some(match w {
        ["proxima", "janela"] | ["janela", "proxima"] | ["outra", "janela"] => {
            Command::CycleWindow { next: true }
        }
        ["janela", "anterior"] => Command::CycleWindow { next: false },
        ["janela", d] | [d] => Command::FocusDirection(direction(d)?),
        _ => return None,
    })
}

fn direction(word: &str) -> Option<Direction> {
    Some(match word {
        "esquerda" => Direction::Left,
        "direita" => Direction::Right,
        "cima" => Direction::Up,
        "baixo" => Direction::Down,
        _ => return None,
    })
}

fn edge_phrase(w: &[&str]) -> Option<Command> {
    let w = w.strip_suffix(&["pagina"]).unwrap_or(w);
    Some(match w {
        // "Alto" sozinho é quase sempre "Otto" ou "pare" mal ouvido: não rola a página.
        ["topo"] | ["inicio"] | ["comeco"] => Command::ScrollEdge { top: true },
        ["fim"] | ["final"] | ["fundo"] => Command::ScrollEdge { top: false },
        _ => return None,
    })
}

fn amount(rest: &[&str]) -> Amount {
    for (i, word) in rest.iter().enumerate() {
        match *word {
            "pouco" | "pouquinho" | "pouquinhos" | "bocado" | "devagar" => return Amount::Little,
            "muito" | "bastante" | "monte" | "rapido" => return Amount::Lot,
            "vezes" | "vez" => {
                if let Some(n) = i.checked_sub(1).and_then(|j| num(rest[j])) {
                    return Amount::Times(n.clamp(1, 10) as u8);
                }
            }
            _ => {}
        }
    }
    Amount::Normal
}

/// Key names as spoken, mapped to the names the input backends accept.
fn key_name(word: &str) -> Option<&'static str> {
    Some(match word {
        "enter" | "inter" | "enti" | "return" | "retorno" | "confirmar" => "Return",
        "esc" | "escape" | "esque" | "esqui" | "isqui" | "escapi" | "isc" => "Escape",
        "tab" | "tabe" | "tabi" | "tabulacao" | "tabular" => "Tab",
        "espaco" | "space" | "barra de espaco" => "space",
        "backspace" | "becspeis" | "voltar" => "BackSpace",
        "delete" | "del" | "deletar" | "apagar" => "Delete",
        "home" | "inicio" => "Home",
        "end" | "fim" => "End",
        "pageup" => "Prior",
        "pagedown" => "Next",
        "cima" => "Up",
        "baixo" => "Down",
        "esquerda" => "Left",
        "direita" => "Right",
        "a" | "b" | "c" | "d" | "e" | "f" | "g" | "h" | "i" | "j" | "k" | "l" | "m" | "n" | "o"
        | "p" | "q" | "r" | "s" | "t" | "u" | "v" | "w" | "x" | "y" | "z" => {
            // Single letters only make sense with a modifier; the caller checks.
            return LETTERS.iter().find(|l| **l == word).copied();
        }
        _ => {
            let n = word.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())?;
            return F_KEYS.get(usize::from(n).checked_sub(1)?).copied();
        }
    })
}

const LETTERS: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];
const F_KEYS: &[&str] = &[
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];

fn modifier(word: &str) -> Option<&'static str> {
    Some(match word {
        "control" | "controle" | "ctrl" | "contrl" | "controu" | "ctl" => "ctrl",
        "shift" | "xifte" | "chifte" | "shifte" | "maiuscula" => "shift",
        "alt" | "alti" | "auti" | "alte" => "alt",
        "super" | "windows" | "meta" | "win" | "suppa" => "super",
        _ => return None,
    })
}

/// "control shift t", "seta para baixo", "efe cinco", "enter duas vezes".
fn chord(w: &[&str]) -> Option<(Vec<String>, u8)> {
    let mut words = w.to_vec();
    let mut times = 1;
    if let Some(i) = words.iter().position(|x| *x == "vezes" || *x == "vez")
        && i > 0
        && let Some(n) = num(words[i - 1])
    {
        times = n.clamp(1, 10) as u8;
        words.truncate(i - 1);
    }
    words.retain(|x| !matches!(*x, "tecla" | "botao" | "mais" | "seta" | "flecha"));
    // "efe cinco" → "f5"
    let mut joined = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if matches!(words[i], "efe" | "f")
            && let Some(n) = words.get(i + 1).and_then(|n| num(n))
        {
            joined.push(format!("f{n}"));
            i += 2;
            continue;
        }
        if words[i] == "page" || words[i] == "pagina" {
            match words.get(i + 1).copied() {
                Some("up" | "cima") => joined.push("pageup".into()),
                Some("down" | "baixo") => joined.push("pagedown".into()),
                _ => return None,
            }
            i += 2;
            continue;
        }
        if words[i] == "barra" && words.get(i + 1) == Some(&"espaco") {
            joined.push("espaco".into());
            i += 2;
            continue;
        }
        joined.push(words[i].to_owned());
        i += 1;
    }
    let (last, mods) = joined.split_last()?;
    let mut chord = Vec::new();
    for m in mods {
        let m = modifier(m)?;
        if !chord.iter().any(|c| c == m) {
            chord.push(m.to_owned());
        }
    }
    let key = key_name(last)?;
    if key.len() == 1 && chord.is_empty() {
        return None;
    }
    chord.push(key.to_owned());
    Some((chord, times))
}

const SITES: &[(&str, &str)] = &[
    ("youtube", "youtube.com"),
    ("iutubi", "youtube.com"),
    ("google", "google.com"),
    ("gmail", "mail.google.com"),
    ("email", "mail.google.com"),
    ("github", "github.com"),
    ("g1", "g1.globo.com"),
    ("globo", "globo.com"),
    ("uol", "uol.com.br"),
    ("wikipedia", "pt.wikipedia.org"),
    ("twitter", "x.com"),
    ("reddit", "reddit.com"),
    ("instagram", "instagram.com"),
    ("facebook", "facebook.com"),
    ("linkedin", "linkedin.com"),
    ("netflix", "netflix.com"),
    ("chatgpt", "chatgpt.com"),
    ("whatsapp", "web.whatsapp.com"),
    ("drive", "drive.google.com"),
    ("mapas", "maps.google.com"),
    ("maps", "maps.google.com"),
    ("agenda", "calendar.google.com"),
    ("calendario", "calendar.google.com"),
    ("amazon", "amazon.com.br"),
    ("mercadolivre", "mercadolivre.com.br"),
];

fn valid_host_path(s: &str) -> bool {
    let (host, path) = s.split_once('/').unwrap_or((s, ""));
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && labels
            .last()
            .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b))
}

/// A site said aloud: "g1 ponto globo ponto com", "youtube.com", "o site do github".
fn site(w: &[&str], require_marker: bool) -> Option<String> {
    let mut w = w;
    let mut marker = false;
    while let [first, rest @ ..] = w {
        if matches!(*first, "site" | "endereco" | "url" | "link") {
            w = rest;
            marker = true;
        } else {
            break;
        }
    }
    if w.is_empty() {
        return None;
    }
    let mut s = String::new();
    let mut spoken_dot = false;
    for word in w {
        match *word {
            "ponto" => {
                s.push('.');
                spoken_dot = true;
            }
            "barra" => s.push('/'),
            "traco" | "hifen" => s.push('-'),
            other => s.push_str(other),
        }
    }
    if s.contains('.') {
        let s = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
            .unwrap_or(&s);
        let s = s
            .strip_prefix("www.")
            .map(|r| format!("www.{r}"))
            .unwrap_or_else(|| s.to_owned());
        return valid_host_path(&s).then(|| format!("https://{s}"));
    }
    if require_marker && !marker && !spoken_dot {
        return None;
    }
    SITES
        .iter()
        .find(|(name, _)| *name == s)
        .map(|(_, host)| format!("https://{host}/"))
}

fn app_target(w: &[&str], ctx: &Context<'_>) -> Option<AppTarget> {
    let spoken = w.join(" ");
    if spoken.is_empty() {
        return None;
    }
    if let Some(entry) = ctx.apps.and_then(|apps| apps.find(&spoken)) {
        return Some(AppTarget {
            label: entry.name.clone(),
            classes: entry.classes.clone(),
            launch: Some(entry.launch.clone()),
            role: entry.launch.omarchy.is_some(),
        });
    }
    // A running window whose class names the app ("vai pro brave" with a
    // brave-browser window open but no desktop entry).
    let joined = w.join("");
    if joined.chars().count() < 3 {
        return None;
    }
    ctx.windows.iter().find_map(|win| {
        let class = win.class.to_lowercase();
        class
            .split(['.', '-', '_', ' '])
            .any(|part| part == joined || (part.len() >= 4 && close(&joined, part)))
            .then(|| AppTarget {
                label: win.class.clone(),
                classes: vec![class.clone()],
                launch: None,
                role: false,
            })
    })
}

fn typing(original: &str, words: &[String]) -> Option<Command> {
    let verb = words.first()?;
    if !matches!(
        verb.as_str(),
        "digita" | "digite" | "digitar" | "escreve" | "escreva" | "escrever"
    ) || words.len() < 2
    {
        return None;
    }
    // Find the verb in the original text and keep everything after it.
    let mut rest = None;
    let mut offset = 0;
    for part in original.split_whitespace() {
        let start = original[offset..].find(part)? + offset;
        let end = start + part.len();
        if tokens(part).first() == Some(verb) {
            rest = Some(original[end..].trim());
            break;
        }
        offset = end;
    }
    // Whisper ends sentences with a period nobody dictated.
    let rest = rest?
        .trim_start_matches([':', ',', ' '])
        .trim_end_matches('.');
    (!rest.is_empty() && !rest.contains(['\n', '\r'])).then(|| Command::Type(rest.to_owned()))
}

fn rule(w: &[&str], ctx: &Context<'_>) -> Option<Command> {
    use BrowserCmd as B;
    use Command as C;
    use EditCmd as E;
    use SystemCmd as S;

    // Window states read the same after any verb: "coloca em tela cheia".
    if w.len() <= 4 && w.ends_with(&["tela", "cheia"])
        || matches!(w, ["fullscreen"] | ["modo", "tela", "cheia"])
    {
        return Some(C::Fullscreen);
    }
    if w.len() <= 4 && w.iter().any(|x| x.starts_with("flutu")) {
        return Some(C::ToggleFloating);
    }

    let (verb, rest) = (w[0], &w[1..]);
    match verb {
        "abrir" => {
            if tab_phrase(rest) == Some(B::NewTab) {
                return Some(C::Browser(B::NewTab));
            }
            return match rest {
                ["aba"] => Some(C::Browser(B::NewTab)),
                ["nova", "janela"] | ["janela", "nova"] | ["outra", "janela"] => {
                    Some(C::Browser(B::NewWindow))
                }
                ["aba", "anonima"] | ["janela", "anonima"] | ["anonima"] => {
                    Some(C::Browser(B::PrivateWindow))
                }
                ["nova", "janela", app @ ..]
                | ["outra", "janela", app @ ..]
                | ["outro", app @ ..]
                | ["novo", app @ ..] => app_target(app, ctx).map(|app| C::OpenApp {
                    app,
                    new_window: true,
                }),
                ["busca"] | ["pesquisa"] | ["barra", "endereco"] => Some(C::Browser(B::AddressBar)),
                _ => {
                    if let Some(url) = site(rest, true) {
                        return Some(C::OpenSite(url));
                    }
                    if ctx.browser_focused
                        && let Some(url) = site(rest, false)
                    {
                        return Some(C::OpenSite(url));
                    }
                    if let Some(app) = app_target(rest, ctx) {
                        return Some(C::OpenApp {
                            app,
                            new_window: false,
                        });
                    }
                    site(rest, false).map(C::OpenSite)
                }
            };
        }
        "fechar" => {
            return match rest {
                []
                | ["janela"]
                | ["isso"]
                | ["app"]
                | ["aplicativo"]
                | ["programa"]
                | ["janela", "atual"]
                | ["janela", "ativa"] => Some(C::CloseWindow),
                ["aba"] | ["tab"] | ["aba", "atual"] => Some(C::Browser(B::CloseTab)),
                ["tela", "cheia"] => Some(C::Fullscreen),
                _ => None,
            };
        }
        "ir" | "voltar" => {
            if verb == "voltar" {
                match rest {
                    [] | ["pagina"] | ["pagina", "anterior"] | ["1", "pagina"] | ["atras"] => {
                        return Some(C::Browser(B::Back));
                    }
                    ["area", "anterior"] | ["ultima", "area"] => {
                        return Some(C::Workspace(WorkspaceTarget::Last));
                    }
                    _ => {}
                }
            }
            if let Some(target) = workspace_phrase(rest) {
                return Some(C::Workspace(target));
            }
            // "vai pra baixo" scrolls; left and right move between windows.
            match rest {
                ["baixo"] => {
                    return Some(C::Scroll {
                        up: false,
                        amount: Amount::Normal,
                    });
                }
                ["cima"] => {
                    return Some(C::Scroll {
                        up: true,
                        amount: Amount::Normal,
                    });
                }
                _ => {}
            }
            if let Some(cmd) = window_phrase(rest) {
                return Some(cmd);
            }
            if let Some(tab) = tab_phrase(rest) {
                return Some(C::Browser(tab));
            }
            if let Some(edge) = edge_phrase(rest) {
                return Some(edge);
            }
            if matches!(rest, ["barra", "endereco"] | ["endereco"]) {
                return Some(C::Browser(B::AddressBar));
            }
            if let Some(url) = site(rest, true) {
                return Some(C::OpenSite(url));
            }
            if ctx.browser_focused
                && let Some(url) = site(rest, false)
            {
                return Some(C::OpenSite(url));
            }
            if let Some(app) = app_target(rest, ctx) {
                return Some(C::FocusApp(app));
            }
            return site(rest, false).map(C::OpenSite);
        }
        "mover" => {
            let (rest, follow) = match rest {
                [head @ .., "sem", "ir"]
                | [head @ .., "sem", "seguir"]
                | [head @ .., "silencio"]
                | [head @ .., "silenciosamente"]
                | [head @ .., "mas", "fica", "aqui"] => (head, false),
                _ => (rest, true),
            };
            let rest = rest.strip_prefix(&["janela"]).unwrap_or(rest);
            let rest = rest.strip_prefix(&["isso"]).unwrap_or(rest);
            let rest = rest.strip_prefix(&["app"]).unwrap_or(rest);
            if let Some(WorkspaceTarget::Number(number)) = workspace_ref(rest) {
                return Some(C::MoveToWorkspace { number, follow });
            }
            return match rest {
                [n] => workspace_number(n).map(|number| C::MoveToWorkspace { number, follow }),
                _ => None,
            };
        }
        "rolar" | "descer" | "subir" => {
            if rest.contains(&"volume") || rest.contains(&"som") {
                return Some(C::System(if verb == "subir" {
                    S::VolumeUp
                } else {
                    S::VolumeDown
                }));
            }
            if rest.contains(&"brilho") {
                return Some(C::System(if verb == "subir" {
                    S::BrightnessUp
                } else {
                    S::BrightnessDown
                }));
            }
            if rest.iter().any(|r| matches!(*r, "fim" | "final" | "fundo")) && verb != "subir" {
                return Some(C::ScrollEdge { top: false });
            }
            if rest
                .iter()
                .any(|r| matches!(*r, "topo" | "inicio" | "comeco"))
                && verb != "descer"
            {
                return Some(C::ScrollEdge { top: true });
            }
            let up = match verb {
                "subir" => true,
                "descer" => false,
                _ if rest.contains(&"cima") => true,
                _ if rest.contains(&"baixo") => false,
                _ => return None,
            };
            if rest
                .iter()
                .any(|r| matches!(*r, "tudo" | "topo" | "fim" | "final" | "inicio"))
            {
                return Some(C::ScrollEdge { top: up });
            }
            if matches!(rest, ["1", "pagina"] | ["pagina", "inteira"]) {
                return Some(C::Page { up });
            }
            let known = |r: &&str| {
                matches!(
                    *r,
                    "cima"
                        | "baixo"
                        | "pouco"
                        | "pouquinho"
                        | "bocado"
                        | "muito"
                        | "bastante"
                        | "mais"
                        | "vezes"
                        | "vez"
                        | "pagina"
                        | "tela"
                        | "devagar"
                        | "rapido"
                        | "monte"
                ) || num(r).is_some()
            };
            if !rest.iter().all(known) {
                return None;
            }
            return Some(C::Scroll {
                up,
                amount: amount(rest),
            });
        }
        "apertar" => {
            return chord(rest).map(|(chord, times)| C::Press { chord, times });
        }
        "copiar" => {
            return match rest {
                [] | ["isso"] | ["texto"] | ["selecao"] | ["selecionado"] => Some(C::Edit(E::Copy)),
                ["tudo"] => Some(C::Edit(E::CopyAll)),
                ["link"] | ["endereco"] | ["url"] => Some(C::Browser(B::CopyAddress)),
                _ => None,
            };
        }
        "colar" => {
            return matches!(rest, [] | ["isso"] | ["aqui"] | ["texto"])
                .then_some(C::Edit(E::Paste));
        }
        "recortar" => return matches!(rest, [] | ["isso"] | ["texto"]).then_some(C::Edit(E::Cut)),
        "desfazer" => {
            return matches!(rest, [] | ["isso"] | ["ultima"]).then_some(C::Edit(E::Undo));
        }
        "refazer" => return matches!(rest, [] | ["isso"]).then_some(C::Edit(E::Redo)),
        "selecionar" => {
            return matches!(
                rest,
                ["tudo"] | ["todo", "texto"] | ["texto", "todo"] | ["tudo", "isso"]
            )
            .then_some(C::Edit(E::SelectAll));
        }
        "apagar" => {
            return match rest {
                ["palavra"] | ["ultima", "palavra"] => Some(C::Edit(E::DeleteWord)),
                ["linha"] => Some(C::Edit(E::DeleteLine)),
                [] | ["isso"] | ["selecao"] => Some(C::Edit(E::Delete)),
                ["tudo"] => Some(C::Edit(E::DeleteAll)),
                _ => None,
            };
        }
        "salvar" => return matches!(rest, [] | ["isso"] | ["arquivo"]).then_some(C::Edit(E::Save)),
        "procurar" => {
            // "Procura X" sozinho é ambíguo (no Drive? no Google? na página?): só vira busca na
            // página quando ele diz "na página" ou "aqui"; o resto vai para o modelo decidir.
            return match rest {
                [] | ["pagina"] | ["aqui"] => Some(C::Browser(B::Find(None))),
                [termo @ .., "pagina"] | [termo @ .., "aqui"] | ["pagina", termo @ ..] | ["aqui", termo @ ..] if !termo.is_empty() && termo.len() <= 4 => {
                    Some(C::Browser(B::Find(Some(termo.join(" ")))))
                }
                _ => None,
            };
        }
        "recarregar" => {
            return matches!(rest, [] | ["pagina"] | ["site"] | ["aba"] | ["tela"])
                .then_some(C::Browser(B::Reload));
        }
        "avancar" => {
            return matches!(rest, [] | ["pagina"] | ["1", "pagina"] | ["frente"])
                .then_some(C::Browser(B::Forward));
        }
        "aumentar" | "diminuir" => {
            let up = verb == "aumentar";
            return match rest {
                ["volume"] | ["som"] | ["audio"] => {
                    Some(C::System(if up { S::VolumeUp } else { S::VolumeDown }))
                }
                ["brilho"] | ["brilho", "tela"] => Some(C::System(if up {
                    S::BrightnessUp
                } else {
                    S::BrightnessDown
                })),
                ["zoom"] | ["letra"] | ["fonte"] | ["tamanho"] => {
                    Some(C::Browser(if up { B::ZoomIn } else { B::ZoomOut }))
                }
                _ => None,
            };
        }
        "maximizar" => return matches!(rest, [] | ["janela"] | ["isso"]).then_some(C::Maximize),
        "minimizar" => return matches!(rest, [] | ["janela"] | ["isso"]).then_some(C::Minimize),
        "travar" => {
            return matches!(
                rest,
                [] | ["tela"] | ["computador"] | ["pc"] | ["notebook"] | ["sistema"] | ["maquina"]
            )
            .then_some(C::System(S::Lock));
        }
        "tirar" => {
            return match rest {
                ["print"]
                | ["print", "tela"]
                | ["foto", "tela"]
                | ["print", "screen"]
                | ["tela"] => Some(C::System(S::Screenshot)),
                ["som"] | ["audio"] => Some(C::System(S::Mute)),
                ["tela", "cheia"] => Some(C::Fullscreen),
                _ => None,
            };
        }
        "silenciar" => {
            return match rest {
                [] | ["som"] | ["audio"] | ["volume"] | ["computador"] => Some(C::System(S::Mute)),
                ["notificacoes"] | ["notificacao"] => Some(C::System(S::DoNotDisturb)),
                _ => None,
            };
        }
        "reabrir" => {
            return matches!(rest, ["aba"] | ["ultima", "aba"] | ["aba", "fechada"])
                .then_some(C::Browser(B::ReopenTab));
        }
        "flutuar" => {
            return matches!(rest, [] | ["janela"] | ["isso"]).then_some(C::ToggleFloating);
        }
        _ => {}
    }

    // Phrases without a leading verb.
    if let Some(target) = workspace_phrase(w) {
        return Some(C::Workspace(target));
    }
    if let Some(tab) = tab_phrase(w) {
        return Some(C::Browser(tab));
    }
    if let Some(edge) = edge_phrase(w) {
        return Some(edge);
    }
    if let Some(cmd) = window_phrase(w).filter(|_| w.len() >= 2) {
        return Some(cmd);
    }
    Some(match w {
        ["pagina", "baixo"] | ["proxima", "pagina"] | ["pagedown"] => C::Page { up: false },
        ["pagina", "cima"] | ["pagina", "anterior"] | ["pageup"] => C::Page { up: true },
        ["print"] | ["print", "tela"] | ["captura", "tela"] | ["print", "screen"] => {
            C::System(S::Screenshot)
        }
        ["volume", "mais", "alto"]
        | ["volume", "alto"]
        | ["mais", "volume"]
        | ["volume", "cima"]
        | ["mais", "alto"]
        | ["volume", "mais"] => C::System(S::VolumeUp),
        ["volume", "mais", "baixo"]
        | ["volume", "baixo"]
        | ["menos", "volume"]
        | ["mais", "baixo"]
        | ["volume", "menos"] => C::System(S::VolumeDown),
        ["mudo"] | ["sem", "som"] | ["modo", "mudo"] => C::System(S::Mute),
        ["volume", n] if num(n).is_some_and(|n| n <= 100) => C::System(S::VolumeSet(num(n)? as u8)),
        ["brilho", "mais", "alto"]
        | ["mais", "brilho"]
        | ["brilho", "cima"]
        | ["brilho", "mais"] => C::System(S::BrightnessUp),
        ["brilho", "mais", "baixo"]
        | ["menos", "brilho"]
        | ["brilho", "baixo"]
        | ["brilho", "menos"] => C::System(S::BrightnessDown),
        ["brilho", n] if num(n).is_some_and(|n| (1..=100).contains(&n)) => {
            C::System(S::BrightnessSet(num(n)? as u8))
        }
        ["mais", "zoom"] | ["zoom", "mais"] => C::Browser(B::ZoomIn),
        ["menos", "zoom"] | ["zoom", "menos"] => C::Browser(B::ZoomOut),
        ["zoom", "normal"] | ["tamanho", "normal"] | ["zoom", "100"] => C::Browser(B::ZoomReset),
        ["modo", "noturno"] | ["luz", "noturna"] | ["filtro", "luz", "azul"] => {
            C::System(S::NightLight)
        }
        ["barra", "endereco"] => C::Browser(B::AddressBar),
        ["nova", "janela"] => C::Browser(B::NewWindow),
        ["janela", "anonima"] | ["aba", "anonima"] => C::Browser(B::PrivateWindow),
        _ => {
            // A bare key or chord: "enter", "esc", "control c", "seta para baixo".
            let first_is_key = modifier(w[0]).is_some()
                || matches!(w[0], "seta" | "flecha" | "tecla" | "efe")
                || (w.len() <= 3 && key_name(w[0]).is_some_and(|k| k.len() > 1));
            if first_is_key && let Some((chord, times)) = chord(w) {
                return Some(C::Press { chord, times });
            }
            return None;
        }
    })
}
