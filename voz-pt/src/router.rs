//! Conversation state around single commands: spoken confirmation of risky
//! plans, "mais um pouco" after a scroll, and "de novo".

use std::time::{Duration, Instant};

use crate::grammar::{AgentCmd, Amount, BrowserCmd, Command, Context, EditCmd, SystemCmd, parse};
use crate::plan::{Plan, Risk, RiskPolicy, confirmation_prompt, plan};

/// Follow-ups ("mais um pouco") only refer to something this recent.
pub const FOLLOW_UP_WINDOW: Duration = Duration::from_secs(15);
/// A risky plan waits this long for "sim"; silence cancels it.
pub const CONFIRM_WINDOW: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Routed {
    /// Execute now.
    Run(Plan),
    /// Say `prompt` and wait for "sim" or "não".
    Confirm { plan: Plan, prompt: String },
    /// The pending plan was confirmed by voice: execute now.
    Confirmed(Plan),
    /// The pending plan was refused or expired.
    Denied(Plan),
    /// "para": stop whatever the agent is doing.
    Stop,
    /// "sim"/"não" with no plan of ours pending. A DeskDive review or the
    /// model's own question may want it, so the caller decides.
    Answer(AgentCmd),
    /// Not a direct command: hand the text to the model.
    NoMatch,
}

#[derive(Debug)]
pub struct Router {
    pub policy: RiskPolicy,
    pending: Option<(Plan, Instant)>,
    last_scroll: Option<(bool, Instant)>,
    last_repeatable: Option<(Command, Instant)>,
}

impl Default for Router {
    fn default() -> Self {
        Self::new(RiskPolicy::default())
    }
}

fn repeatable(command: &Command) -> bool {
    matches!(
        command,
        Command::Scroll { .. }
            | Command::Page { .. }
            | Command::CycleWindow { .. }
            | Command::FocusDirection(_)
            | Command::Press { .. }
            | Command::Browser(
                BrowserCmd::NextTab
                    | BrowserCmd::PreviousTab
                    | BrowserCmd::Back
                    | BrowserCmd::Forward
                    | BrowserCmd::ZoomIn
                    | BrowserCmd::ZoomOut
                    | BrowserCmd::CloseTab
            )
            | Command::Edit(EditCmd::Undo | EditCmd::Redo | EditCmd::DeleteWord | EditCmd::Paste)
            | Command::System(
                SystemCmd::VolumeUp
                    | SystemCmd::VolumeDown
                    | SystemCmd::BrightnessUp
                    | SystemCmd::BrightnessDown
            )
            | Command::Workspace(_)
    )
}

impl Router {
    pub fn new(policy: RiskPolicy) -> Self {
        Self {
            policy,
            pending: None,
            last_scroll: None,
            last_repeatable: None,
        }
    }

    pub fn pending(&self) -> Option<&Plan> {
        self.pending.as_ref().map(|(plan, _)| plan)
    }

    /// Forget a pending confirmation (pause, stop, a new session).
    pub fn clear_pending(&mut self) -> Option<Plan> {
        self.pending.take().map(|(plan, _)| plan)
    }

    pub fn route(&mut self, text: &str, ctx: &Context<'_>, now: Instant) -> Routed {
        let pending = self
            .pending
            .take()
            .filter(|(_, at)| now.duration_since(*at) <= CONFIRM_WINDOW);
        let Some(command) = parse(text, ctx) else {
            // Anything else while a confirmation is open cancels it: fail closed.
            return Routed::NoMatch;
        };
        let command = match command {
            Command::Agent(AgentCmd::Stop) => return Routed::Stop,
            Command::Agent(AgentCmd::Yes) => {
                return match pending {
                    Some((plan, _)) => {
                        self.remember(&plan.command, now);
                        Routed::Confirmed(plan)
                    }
                    None => Routed::Answer(AgentCmd::Yes),
                };
            }
            Command::Agent(AgentCmd::No) => {
                return match pending {
                    Some((plan, _)) => Routed::Denied(plan),
                    None => Routed::Answer(AgentCmd::No),
                };
            }
            Command::ScrollMore => match self.last_scroll {
                Some((up, at)) if now.duration_since(at) <= FOLLOW_UP_WINDOW => Command::Scroll {
                    up,
                    amount: Amount::Little,
                },
                _ => return Routed::NoMatch,
            },
            Command::Repeat => match &self.last_repeatable {
                Some((last, at)) if now.duration_since(*at) <= FOLLOW_UP_WINDOW => last.clone(),
                _ => return Routed::NoMatch,
            },
            other => other,
        };
        let Some(plan) = plan(&command, &self.policy) else {
            return Routed::NoMatch;
        };
        if plan.risk == Risk::Confirm {
            let prompt = confirmation_prompt(&plan);
            self.pending = Some((plan.clone(), now));
            return Routed::Confirm { plan, prompt };
        }
        self.remember(&command, now);
        Routed::Run(plan)
    }

    fn remember(&mut self, command: &Command, now: Instant) {
        if let Command::Scroll { up, .. } = command {
            self.last_scroll = Some((*up, now));
        }
        if repeatable(command) {
            self.last_repeatable = Some((command.clone(), now));
        }
    }
}
