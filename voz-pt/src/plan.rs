//! Commands become short, inspectable plans of desktop steps. Plans are pure
//! data so tests can check exactly what would be sent to Hyprland.

use crate::apps::LaunchSpec;
use crate::grammar::{
    AgentCmd, Amount, AppTarget, BrowserCmd, Command, Direction, EditCmd, SystemCmd,
    WorkspaceTarget,
};

/// One Hyprland dispatch, in the Lua form Hyprland 0.57 configs use and the
/// classic form older (hyprlang) configs use. The executor tries Lua first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub lua: String,
    pub legacy: String,
}

impl Dispatch {
    fn new(lua: impl Into<String>, legacy: impl Into<String>) -> Self {
        Self {
            lua: lua.into(),
            legacy: legacy.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Dispatch(Dispatch),
    /// A fixed command line run by the compositor (never built from raw speech).
    Exec(String),
    /// Start an app; with `focus_existing`, focus a matching window instead.
    Launch {
        app: AppTarget,
        focus_existing: bool,
    },
    /// Focus the most recently used window of an app, starting it if needed.
    Focus(AppTarget),
    /// A key chord as `wtype`/xkb names joined by `+`: "ctrl+t", "alt+Left",
    /// "ctrl+shift+Tab", "Return". Modifiers: ctrl, shift, alt, super.
    Keys(String),
    /// Terminals use Ctrl+Shift for the clipboard.
    ClipboardKeys {
        normal: String,
        terminal: String,
    },
    Text(String),
    /// Wheel notches, positive upward, over the focused window.
    Scroll(i32),
    /// In the focused browser tab when a browser is focused, otherwise in the default browser.
    OpenUrl(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Safe,
    /// Ask "confirma?" and run only after a spoken yes.
    Confirm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub command: Command,
    pub steps: Vec<Step>,
    pub risk: Risk,
    /// Short pt-BR description for the HUD and the spoken confirmation.
    pub summary: String,
}

/// Which commands need a spoken confirmation. The defaults follow DeskDive's
/// review gate for Enter and Delete, and add closing a window, whose unsaved
/// work cannot be brought back. Closing a tab (Ctrl+Shift+T reopens it) and
/// deleting one word (Ctrl+Z restores it) run directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskPolicy {
    pub close_window: bool,
    pub close_tab: bool,
    pub enter: bool,
    pub delete: bool,
    pub lock: bool,
}

impl Default for RiskPolicy {
    fn default() -> Self {
        Self {
            close_window: true,
            close_tab: false,
            enter: true,
            delete: true,
            lock: false,
        }
    }
}

impl RiskPolicy {
    pub fn risk(&self, command: &Command) -> Risk {
        let confirm = match command {
            Command::CloseWindow => self.close_window,
            Command::Browser(BrowserCmd::CloseTab) => self.close_tab,
            Command::Edit(EditCmd::Delete | EditCmd::DeleteAll | EditCmd::DeleteLine) => {
                self.delete
            }
            Command::System(SystemCmd::Lock) => self.lock,
            Command::Press { chord, .. } => {
                let has = |k: &str| chord.iter().any(|c| c.eq_ignore_ascii_case(k));
                let command_key = has("ctrl") || has("super");
                (self.enter && (has("Return") || has("KP_Enter")))
                    || (self.delete && (has("Delete") || has("BackSpace")))
                    || (self.close_window && command_key && (has("w") || has("q")))
                    || (self.close_window && has("alt") && has("F4"))
            }
            _ => false,
        };
        if confirm { Risk::Confirm } else { Risk::Safe }
    }
}

fn keys(chord: &[&str]) -> Step {
    Step::Keys(chord.join("+"))
}

/// A Lua string literal that cannot be closed early by its content.
pub fn lua_string(s: &str) -> String {
    let mut level = 0;
    loop {
        let eq = "=".repeat(level);
        let close = format!("]{eq}]");
        if !s.contains(&close) {
            return format!("[{eq}[{s}]{eq}]");
        }
        level += 1;
    }
}

/// Single-quote for `sh -c`.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub fn exec_dispatch(cmdline: &str) -> Dispatch {
    Dispatch::new(
        format!("hl.dsp.exec_cmd({})", lua_string(cmdline)),
        format!("exec {cmdline}"),
    )
}

fn workspace(target: WorkspaceTarget) -> Dispatch {
    match target {
        // Omarchy maps workspace slots per monitor; fall back to the plain number.
        WorkspaceTarget::Number(n) => Dispatch::new(
            format!(
                "o and o.workspaces and o.workspaces.focus({n}) or hl.dsp.focus({{ workspace = \"{n}\" }})"
            ),
            format!("workspace {n}"),
        ),
        WorkspaceTarget::Next => {
            Dispatch::new("hl.dsp.focus({ workspace = \"m+1\" })", "workspace m+1")
        }
        WorkspaceTarget::Previous => {
            Dispatch::new("hl.dsp.focus({ workspace = \"m-1\" })", "workspace m-1")
        }
        WorkspaceTarget::Last => Dispatch::new(
            "hl.dsp.focus({ workspace = \"previous_per_monitor\" })",
            "workspace previous_per_monitor",
        ),
    }
}

fn move_window(n: u8, follow: bool) -> Dispatch {
    if follow {
        Dispatch::new(
            format!(
                "o and o.workspaces and o.workspaces.move_window({n}) or hl.dsp.window.move({{ workspace = \"{n}\" }})"
            ),
            format!("movetoworkspace {n}"),
        )
    } else {
        Dispatch::new(
            format!(
                "o and o.workspaces and o.workspaces.move_window({n}, false) or hl.dsp.window.move({{ workspace = \"{n}\", follow = false }})"
            ),
            format!("movetoworkspacesilent {n}"),
        )
    }
}

/// Wheel notches for one scroll command.
pub fn notches(amount: Amount) -> i32 {
    match amount {
        Amount::Little => 4,
        Amount::Normal => 12,
        Amount::Lot => 30,
        Amount::Times(n) => 12 * i32::from(n),
    }
}

pub fn plan(command: &Command, policy: &RiskPolicy) -> Option<Plan> {
    use BrowserCmd as B;
    use Command as C;
    use EditCmd as E;
    use SystemCmd as S;
    let d = |lua: &str, legacy: &str| Step::Dispatch(Dispatch::new(lua, legacy));
    let exec = |cmd: &str| Step::Exec(cmd.to_owned());
    let (steps, summary): (Vec<Step>, String) = match command {
        C::Agent(_) | C::Repeat | C::ScrollMore => return None,
        C::OpenApp { app, new_window } => (
            vec![Step::Launch {
                app: app.clone(),
                focus_existing: !new_window && !app.role,
            }],
            format!("Abrir {}", app.label),
        ),
        C::FocusApp(app) => (
            vec![Step::Focus(app.clone())],
            format!("Ir para {}", app.label),
        ),
        C::CycleWindow { next } => (
            vec![
                if *next {
                    d("hl.dsp.window.cycle_next()", "cyclenext")
                } else {
                    d(
                        "hl.dsp.window.cycle_next({ next = false })",
                        "cyclenext prev",
                    )
                },
                d("hl.dsp.window.bring_to_top()", "bringactivetotop"),
            ],
            if *next {
                "Próxima janela"
            } else {
                "Janela anterior"
            }
            .into(),
        ),
        C::FocusDirection(dir) => {
            let (l, name) = match dir {
                Direction::Left => ("l", "à esquerda"),
                Direction::Right => ("r", "à direita"),
                Direction::Up => ("u", "acima"),
                Direction::Down => ("d", "abaixo"),
            };
            (
                vec![Step::Dispatch(Dispatch::new(
                    format!("hl.dsp.focus({{ direction = \"{l}\" }})"),
                    format!("movefocus {l}"),
                ))],
                format!("Janela {name}"),
            )
        }
        C::Workspace(target) => (
            vec![Step::Dispatch(workspace(*target))],
            match target {
                WorkspaceTarget::Number(n) => format!("Área {n}"),
                WorkspaceTarget::Next => "Próxima área".into(),
                WorkspaceTarget::Previous => "Área anterior".into(),
                WorkspaceTarget::Last => "Última área usada".into(),
            },
        ),
        C::MoveToWorkspace { number, follow } => (
            vec![Step::Dispatch(move_window(*number, *follow))],
            format!("Mandar a janela para a área {number}"),
        ),
        C::CloseWindow => (
            vec![d("hl.dsp.window.close()", "killactive")],
            "Fechar a janela".into(),
        ),
        C::Fullscreen => (
            vec![d(
                "hl.dsp.window.fullscreen({ mode = \"fullscreen\" })",
                "fullscreen 0",
            )],
            "Tela cheia".into(),
        ),
        C::Maximize => (
            vec![d(
                "hl.dsp.window.fullscreen({ mode = \"maximized\" })",
                "fullscreen 1",
            )],
            "Maximizar".into(),
        ),
        C::ToggleFloating => (
            vec![d(
                "hl.dsp.window.float({ action = \"toggle\" })",
                "togglefloating",
            )],
            "Flutuar ou encaixar a janela".into(),
        ),
        C::Minimize => (
            vec![exec("omarchy-hyprland-window-minimize")],
            "Minimizar".into(),
        ),
        C::Browser(cmd) => {
            let (steps, summary): (Vec<Step>, &str) = match cmd {
                B::NewTab => (vec![keys(&["ctrl", "t"])], "Nova aba"),
                B::CloseTab => (vec![keys(&["ctrl", "w"])], "Fechar a aba"),
                B::ReopenTab => (vec![keys(&["ctrl", "shift", "t"])], "Reabrir a aba"),
                B::NextTab => (vec![keys(&["ctrl", "Tab"])], "Próxima aba"),
                B::PreviousTab => (vec![keys(&["ctrl", "shift", "Tab"])], "Aba anterior"),
                B::Tab(n) => {
                    let n = n.to_string();
                    (vec![Step::Keys(format!("ctrl+{n}"))], "Ir para a aba")
                }
                B::LastTab => (vec![keys(&["ctrl", "9"])], "Última aba"),
                B::Back => (vec![keys(&["alt", "Left"])], "Voltar"),
                B::Forward => (vec![keys(&["alt", "Right"])], "Avançar"),
                B::Reload => (vec![keys(&["ctrl", "r"])], "Recarregar"),
                B::AddressBar => (vec![keys(&["ctrl", "l"])], "Barra de endereço"),
                B::Find(None) => (vec![keys(&["ctrl", "f"])], "Procurar na página"),
                B::Find(Some(text)) => (
                    vec![keys(&["ctrl", "f"]), Step::Text(text.clone())],
                    "Procurar na página",
                ),
                B::ZoomIn => (vec![keys(&["ctrl", "equal"])], "Aumentar o zoom"),
                B::ZoomOut => (vec![keys(&["ctrl", "minus"])], "Diminuir o zoom"),
                B::ZoomReset => (vec![keys(&["ctrl", "0"])], "Zoom normal"),
                B::NewWindow => (vec![keys(&["ctrl", "n"])], "Nova janela"),
                B::PrivateWindow => (vec![keys(&["ctrl", "shift", "n"])], "Janela anônima"),
                B::CopyAddress => (
                    vec![
                        keys(&["ctrl", "l"]),
                        keys(&["ctrl", "c"]),
                        keys(&["Escape"]),
                    ],
                    "Copiar o endereço",
                ),
            };
            (steps, summary.into())
        }
        C::OpenSite(url) => (vec![Step::OpenUrl(url.clone())], format!("Abrir {url}")),
        C::Scroll { up, amount } => {
            let n = notches(*amount);
            (
                vec![Step::Scroll(if *up { n } else { -n })],
                if *up {
                    "Rolar para cima"
                } else {
                    "Rolar para baixo"
                }
                .into(),
            )
        }
        C::ScrollEdge { top } => (
            vec![if *top {
                keys(&["ctrl", "Home"])
            } else {
                keys(&["ctrl", "End"])
            }],
            if *top { "Ir ao topo" } else { "Ir ao fim" }.into(),
        ),
        C::Page { up } => (
            vec![if *up {
                keys(&["Prior"])
            } else {
                keys(&["Next"])
            }],
            if *up {
                "Página acima"
            } else {
                "Página abaixo"
            }
            .into(),
        ),
        C::Edit(cmd) => {
            let clip = |key: &str| Step::ClipboardKeys {
                normal: format!("ctrl+{key}"),
                terminal: format!("ctrl+shift+{key}"),
            };
            let (steps, summary): (Vec<Step>, &str) = match cmd {
                E::Copy => (vec![clip("c")], "Copiar"),
                E::Paste => (vec![clip("v")], "Colar"),
                E::Cut => (vec![keys(&["ctrl", "x"])], "Recortar"),
                E::Undo => (vec![keys(&["ctrl", "z"])], "Desfazer"),
                E::Redo => (vec![keys(&["ctrl", "shift", "z"])], "Refazer"),
                E::SelectAll => (vec![keys(&["ctrl", "a"])], "Selecionar tudo"),
                E::CopyAll => (vec![keys(&["ctrl", "a"]), clip("c")], "Copiar tudo"),
                E::DeleteWord => (vec![keys(&["ctrl", "BackSpace"])], "Apagar a palavra"),
                E::DeleteLine => (
                    vec![keys(&["shift", "Home"]), keys(&["BackSpace"])],
                    "Apagar a linha",
                ),
                E::Delete => (vec![keys(&["Delete"])], "Apagar"),
                E::DeleteAll => (vec![keys(&["ctrl", "a"]), keys(&["Delete"])], "Apagar tudo"),
                E::Save => (vec![keys(&["ctrl", "s"])], "Salvar"),
            };
            (steps, summary.into())
        }
        C::Press { chord, times } => {
            let steps = (0..*times).map(|_| Step::Keys(chord.join("+"))).collect();
            (steps, format!("Apertar {}", chord.join("+")))
        }
        C::Type(text) => (
            vec![Step::Text(text.clone())],
            format!("Digitar \"{text}\""),
        ),
        C::System(cmd) => {
            let (cmd, summary) = match cmd {
                S::VolumeUp => (
                    "omarchy-audio-output-volume raise".to_owned(),
                    "Aumentar o volume".to_owned(),
                ),
                S::VolumeDown => (
                    "omarchy-audio-output-volume lower".into(),
                    "Diminuir o volume".into(),
                ),
                S::Mute => (
                    "omarchy-audio-output-volume mute-toggle".into(),
                    "Silenciar".into(),
                ),
                S::VolumeSet(n) => (
                    format!("wpctl set-volume @DEFAULT_AUDIO_SINK@ {n}%"),
                    format!("Volume em {n}%"),
                ),
                S::BrightnessUp => (
                    "omarchy-brightness-display +5%".into(),
                    "Aumentar o brilho".into(),
                ),
                S::BrightnessDown => (
                    "omarchy-brightness-display 5%-".into(),
                    "Diminuir o brilho".into(),
                ),
                S::BrightnessSet(n) => (
                    format!("omarchy-brightness-display {n}%"),
                    format!("Brilho em {n}%"),
                ),
                S::Screenshot => (
                    "omarchy-capture-screenshot fullscreen".into(),
                    "Captura de tela".into(),
                ),
                S::Lock => ("omarchy-system-lock".into(), "Travar a tela".into()),
                S::NightLight => ("omarchy-toggle-nightlight".into(), "Luz noturna".into()),
                S::DoNotDisturb => (
                    "omarchy-toggle-notification-silencing".into(),
                    "Não perturbe".into(),
                ),
            };
            (vec![Step::Exec(cmd)], summary)
        }
    };
    Some(Plan {
        risk: policy.risk(command),
        command: command.clone(),
        steps,
        summary,
    })
}

/// Launch line for an app: `uwsm-app` on Omarchy, the bare command elsewhere.
pub fn launch_line(spec: &LaunchSpec, uwsm: bool) -> String {
    if uwsm {
        if let Some(omarchy) = &spec.omarchy {
            return omarchy.clone();
        }
        if let Some(id) = &spec.desktop_id {
            return format!("uwsm-app -- {}", sh_quote(&format!("{id}.desktop")));
        }
        return format!("uwsm-app -- {}", spec.command);
    }
    spec.command.clone()
}

/// Spoken prompt for a plan waiting for confirmation.
pub fn confirmation_prompt(plan: &Plan) -> String {
    format!("{}. Confirma?", plan.summary)
}

pub fn agent_label(cmd: AgentCmd) -> &'static str {
    match cmd {
        AgentCmd::Stop => "Parar",
        AgentCmd::Yes => "Sim",
        AgentCmd::No => "Não",
    }
}
