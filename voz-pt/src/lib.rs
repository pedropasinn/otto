//! Comandos de voz diretos em português, sem modelo de linguagem.
//!
//! O texto que vem do reconhecedor de voz passa por uma gramática fixa de
//! pt-BR ([`grammar`]), vira um plano curto de passos ([`plan`]) e então
//! linhas de comando prontas (`hyprctl dispatch`, `wtype`, `wlrctl`;
//! [`commands`]). Frases que não são comandos voltam como
//! [`Routed::NoMatch`] e seguem para o modelo sem alteração.
//!
//! Safety rules the caller keeps: never run while the user has paused the
//! agent; "para" ([`Routed::Stop`]) stops whatever is running; risky plans
//! (closing a window, Enter, Delete) come back as [`Routed::Confirm`] and
//! run only after a spoken "sim" ([`Routed::Confirmed`]).
//!
//! The crate has no dependencies and executes nothing by itself.
//!
//! ```
//! use voz_pt::{Voz, Desktop, Routed};
//! let mut voz = Voz::new(voz_pt::AppCatalog::from_entries(vec![]), voz_pt::Executor { uwsm: true });
//! let desktop = Desktop::default();
//! match voz.route("área três", &desktop) {
//!     Routed::Run(plan) => {
//!         let cmds = voz.commands(&plan, &desktop).unwrap();
//!         assert_eq!(cmds[0].argv[0], "hyprctl");
//!     }
//!     other => panic!("{other:?}"),
//! }
//! ```
//!
//! Some phrasing ideas come from Opensky (`app/commands.js`,
//! `app/shortcuts.js`, `app/phrases.json`; MIT License, Copyright (c) 2026
//! Saad Kamal and Opensky contributors).

pub mod apps;
pub mod commands;
pub mod grammar;
pub mod plan;
pub mod router;
pub mod text;

#[cfg(test)]
mod tests;

use std::time::Instant;

pub use apps::{AppCatalog, AppEntry, LaunchSpec};
pub use commands::{Client, Cmd, Desktop, Executor};
pub use grammar::{AgentCmd, Command, Context, WindowHint, parse};
pub use plan::{Plan, Risk, RiskPolicy, Step};
pub use router::{Routed, Router};

/// Grammar, conversation state (confirmations, "mais um pouco") and the
/// command-line mapping, ready to use.
pub struct Voz {
    pub router: Router,
    pub catalog: AppCatalog,
    pub executor: Executor,
}

impl Voz {
    pub fn new(catalog: AppCatalog, executor: Executor) -> Self {
        Self {
            router: Router::default(),
            catalog,
            executor,
        }
    }

    /// Installed apps from the XDG desktop entries, launch mode from the environment.
    pub fn from_env() -> Self {
        Self::new(AppCatalog::load(), Executor::from_env())
    }

    /// Route one utterance. `desktop` lets "vai pro X" name a running app
    /// and tells site navigation whether a browser is in front.
    pub fn route(&mut self, text: &str, desktop: &Desktop) -> Routed {
        let windows: Vec<WindowHint> = desktop
            .clients
            .iter()
            .map(|c| WindowHint {
                class: c.class.clone(),
                title: c.title.clone(),
            })
            .collect();
        let ctx = Context {
            apps: Some(&self.catalog),
            windows: &windows,
            browser_focused: desktop.active.as_ref().is_some_and(Client::is_browser),
        };
        self.router.route(text, &ctx, Instant::now())
    }

    /// Grammar check only, without desktop state: is this a direct command?
    /// A bare "sim"/"não" counts only while one of our plans waits for it.
    pub fn recognizes(&self, text: &str) -> bool {
        let ctx = Context {
            apps: Some(&self.catalog),
            ..Context::default()
        };
        match parse(text, &ctx) {
            Some(Command::Agent(AgentCmd::Yes | AgentCmd::No)) => self.router.pending().is_some(),
            Some(_) => true,
            None => false,
        }
    }

    pub fn commands(&self, plan: &Plan, desktop: &Desktop) -> Result<Vec<Cmd>, String> {
        self.executor.commands(plan, desktop)
    }
}
