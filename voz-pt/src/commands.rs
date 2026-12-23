//! Plans become ready-to-run command lines (`hyprctl`, `wtype`, `wlrctl`).
//! Nothing here executes anything: the caller runs each [`Cmd`] in order,
//! and tries `fallback` when `argv` fails (Lua dispatch first, then the
//! classic Hyprland syntax).
//!
//! Some steps depend on the desktop at that moment (is the focused window a
//! terminal or a browser? is the app already open?). The caller passes a
//! [`Desktop`] snapshot built from `hyprctl clients -j` and
//! `hyprctl activewindow -j`.

use crate::grammar::AppTarget;
use crate::plan::{Dispatch, Plan, Step, exec_dispatch, launch_line, sh_quote};

/// A window as `hyprctl clients -j` reports it, reduced to what plans need.
/// Field names follow the JSON keys (`initialClass`, `focusHistoryID`, ...).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Client {
    pub address: String,
    pub class: String,
    pub initial_class: String,
    pub title: String,
    /// `tags`; Omarchy tags terminals with "terminal*".
    pub tags: Vec<String>,
    pub at: (i32, i32),
    pub size: (i32, i32),
    /// 0 is the window focused most recently.
    pub focus_history_id: i64,
}

impl Client {
    pub fn is_terminal(&self) -> bool {
        const TERMINALS: &[&str] = &[
            "foot",
            "footclient",
            "alacritty",
            "kitty",
            "ghostty",
            "com.mitchellh.ghostty",
            "org.wezfurlong.wezterm",
            "wezterm",
            "xterm",
            "konsole",
            "org.gnome.console",
            "gnome-terminal-server",
            "org.omarchy.terminal",
        ];
        self.tags
            .iter()
            .any(|t| t.trim_end_matches('*') == "terminal")
            || TERMINALS.contains(&self.class.to_lowercase().as_str())
    }

    /// A full browser window. Omarchy web apps are Chromium windows with a
    /// `chrome-<site>__-Default` class and no address bar, so they do not count.
    pub fn is_browser(&self) -> bool {
        let class = self.class.to_lowercase();
        if class.contains("__") {
            return false;
        }
        [
            "brave",
            "chrom",
            "firefox",
            "vivaldi",
            "opera",
            "zen",
            "librewolf",
            "edge",
            "epiphany",
        ]
        .iter()
        .any(|b| class.contains(b))
    }

    fn matches(&self, app: &AppTarget) -> bool {
        let class = self.class.to_lowercase();
        let initial = self.initial_class.to_lowercase();
        if app.classes.iter().any(|c| *c == class || *c == initial) {
            return true;
        }
        let label = app.label.to_lowercase();
        label.len() >= 3 && class.split(['.', '-', '_', ' ']).any(|part| part == label)
    }
}

/// The most recently focused window of an app.
pub fn find_client<'a>(clients: &'a [Client], app: &AppTarget) -> Option<&'a Client> {
    clients
        .iter()
        .filter(|c| c.matches(app))
        .min_by_key(|c| c.focus_history_id)
}

/// What the desktop looks like right now.
#[derive(Clone, Debug, Default)]
pub struct Desktop {
    pub clients: Vec<Client>,
    pub active: Option<Client>,
}

/// One command line to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub argv: Vec<String>,
    /// Run this instead when `argv` fails (non-zero exit, or `hyprctl`
    /// printing anything other than "ok").
    pub fallback: Option<Vec<String>>,
    /// Wait this long before running, so the app can react to the previous
    /// step (Ctrl+L before typing a URL).
    pub settle_ms: u64,
}

impl Cmd {
    fn new(argv: Vec<String>) -> Self {
        Self {
            argv,
            fallback: None,
            settle_ms: 0,
        }
    }

    /// Shell-like rendering for logs and tests.
    pub fn display(&self) -> String {
        self.argv
            .iter()
            .map(|a| {
                if a.is_empty()
                    || a.contains(|c: char| {
                        !(c.is_ascii_alphanumeric() || "-_+=.:/@%,".contains(c))
                    })
                {
                    sh_quote(a)
                } else {
                    a.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_owned()).collect()
}

pub fn hyprctl(dispatch: &Dispatch) -> Cmd {
    Cmd {
        argv: argv(&["hyprctl", "dispatch", &dispatch.lua]),
        // The classic form has its own arguments: "dispatch workspace 3".
        fallback: Some(
            ["hyprctl", "dispatch"]
                .into_iter()
                .map(str::to_owned)
                .chain(split_legacy(&dispatch.legacy))
                .collect(),
        ),
        settle_ms: 0,
    }
}

/// "exec uwsm-app -- 'x.desktop'" keeps the command as one argument.
fn split_legacy(legacy: &str) -> Vec<String> {
    match legacy.split_once(' ') {
        Some((name, rest)) => vec![name.to_owned(), rest.to_owned()],
        None => vec![legacy.to_owned()],
    }
}

/// `wtype` for a chord such as "ctrl+shift+t": hold modifiers, tap the key, release.
pub fn wtype_chord(chord: &str) -> Cmd {
    let parts: Vec<&str> = chord.split('+').filter(|p| !p.is_empty()).collect();
    let (key, mods) = parts.split_last().expect("chord has a key");
    let modifier = |m: &str| match m {
        "super" => "logo".to_owned(),
        other => other.to_owned(),
    };
    let mut args = vec!["wtype".to_owned()];
    for m in mods {
        args.push("-M".into());
        args.push(modifier(m));
    }
    args.push("-k".into());
    args.push((*key).to_owned());
    for m in mods.iter().rev() {
        args.push("-m".into());
        args.push(modifier(m));
    }
    Cmd::new(args)
}

pub fn wtype_text(text: &str) -> Cmd {
    Cmd::new(vec!["wtype".into(), "--".into(), text.into()])
}

/// Turns plan steps into command lines.
#[derive(Clone, Copy, Debug)]
pub struct Executor {
    /// Launch through `uwsm-app` and Omarchy's launchers (a normal Omarchy
    /// session). Off for a nested test compositor, whose apps must not end
    /// up in the user's real session.
    pub uwsm: bool,
}

impl Executor {
    /// `uwsm-app` on PATH and `VOZ_LAUNCH` not set to "direct".
    pub fn from_env() -> Self {
        let direct = std::env::var("VOZ_LAUNCH").is_ok_and(|v| v.eq_ignore_ascii_case("direct"));
        let uwsm = !direct
            && std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path).any(|dir| dir.join("uwsm-app").is_file())
            });
        Self { uwsm }
    }

    fn launch(&self, app: &AppTarget) -> Option<Cmd> {
        let spec = app.launch.as_ref()?;
        Some(hyprctl(&exec_dispatch(&launch_line(spec, self.uwsm))))
    }

    fn focus(client: &Client) -> Cmd {
        hyprctl(&Dispatch {
            lua: format!(
                "hl.dsp.focus({{ window = \"address:{}\" }})",
                client.address
            ),
            legacy: format!("focuswindow address:{}", client.address),
        })
    }

    /// Command lines for a plan. `Err` names an app that is neither open nor
    /// launchable.
    pub fn commands(&self, plan: &Plan, desktop: &Desktop) -> Result<Vec<Cmd>, String> {
        let mut out: Vec<Cmd> = Vec::new();
        let mut previous_was_input = false;
        let in_terminal = desktop.active.as_ref().is_some_and(Client::is_terminal);
        let in_browser = desktop.active.as_ref().is_some_and(Client::is_browser);
        for step in &plan.steps {
            let is_input = matches!(
                step,
                Step::Keys(_) | Step::ClipboardKeys { .. } | Step::Text(_)
            );
            let settle = if is_input && previous_was_input {
                40
            } else {
                0
            };
            previous_was_input = is_input;
            let mut cmds = match step {
                Step::Dispatch(d) => vec![hyprctl(d)],
                Step::Exec(cmd) => vec![hyprctl(&exec_dispatch(cmd))],
                Step::Launch {
                    app,
                    focus_existing,
                } => {
                    let existing = focus_existing
                        .then(|| find_client(&desktop.clients, app))
                        .flatten();
                    match existing {
                        Some(client) => vec![Self::focus(client)],
                        None => vec![self.launch(app).ok_or_else(|| app.label.clone())?],
                    }
                }
                Step::Focus(app) => match find_client(&desktop.clients, app) {
                    Some(client) => vec![Self::focus(client)],
                    None => vec![self.launch(app).ok_or_else(|| app.label.clone())?],
                },
                Step::Keys(chord) => vec![wtype_chord(chord)],
                Step::ClipboardKeys { normal, terminal } => {
                    vec![wtype_chord(if in_terminal { terminal } else { normal })]
                }
                Step::Text(text) => vec![wtype_text(text)],
                Step::Scroll(notches) => {
                    let mut cmds = Vec::new();
                    // Wheel events go to the surface under the pointer: put it
                    // over the focused window first.
                    if let Some(w) = desktop
                        .active
                        .as_ref()
                        .filter(|w| w.size.0 > 0 && w.size.1 > 0)
                    {
                        let (x, y) = (w.at.0 + w.size.0 / 2, w.at.1 + w.size.1 / 2);
                        cmds.push(hyprctl(&Dispatch {
                            lua: format!("hl.dsp.cursor.move({{ x = {x}, y = {y} }})"),
                            legacy: format!("movecursor {x} {y}"),
                        }));
                    }
                    // wlrctl: positive dy scrolls down; plans use positive for up.
                    let dy = -notches * 15;
                    cmds.push(Cmd::new(vec![
                        "wlrctl".into(),
                        "pointer".into(),
                        "scroll".into(),
                        dy.to_string(),
                        "0".into(),
                    ]));
                    cmds
                }
                Step::OpenUrl(url) => {
                    if in_browser {
                        vec![
                            wtype_chord("ctrl+l"),
                            Cmd {
                                settle_ms: 60,
                                ..wtype_text(url)
                            },
                            Cmd {
                                settle_ms: 20,
                                ..wtype_chord("Return")
                            },
                        ]
                    } else if self.uwsm {
                        vec![hyprctl(&exec_dispatch(&format!(
                            "omarchy-launch-browser {}",
                            sh_quote(url)
                        )))]
                    } else {
                        vec![hyprctl(&exec_dispatch(&format!(
                            "xdg-open {}",
                            sh_quote(url)
                        )))]
                    }
                }
            };
            if let Some(first) = cmds.first_mut() {
                first.settle_ms = first.settle_ms.max(settle);
            }
            out.append(&mut cmds);
        }
        Ok(out)
    }
}
