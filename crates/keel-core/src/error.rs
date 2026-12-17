use std::fmt;

/// Why a simulation could not be set up or driven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimError {
    TooManyActions(usize),
    InvalidActionName(String),
    DuplicateAction(String),
    UnknownAction {
        name: String,
        /// Comma-separated declared names.
        declared: String,
    },
    /// A setting was passed or read that `Simulation::SETTINGS` does not
    /// declare. Declaring settings is what lets replays record all of them.
    UndeclaredSetting {
        name: String,
        declared: String,
    },
    BadSetting {
        name: String,
        value: String,
        expected: &'static str,
    },
    /// Input scheduled for a tick that has already run.
    PastTick {
        tick: u64,
        next: u64,
    },
    ZeroTickRate,
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyActions(n) => write!(
                f,
                "{n} actions declared, at most {} allowed",
                crate::MAX_ACTIONS
            ),
            Self::InvalidActionName(name) => write!(
                f,
                "invalid action name {name:?} (must be non-empty, without whitespace)"
            ),
            Self::DuplicateAction(name) => write!(f, "action {name:?} declared twice"),
            Self::UnknownAction { name, declared } => {
                write!(f, "unknown action {name:?} (declared: {declared})")
            }
            Self::UndeclaredSetting { name, declared } => {
                write!(f, "undeclared setting {name:?} (declared: {declared})")
            }
            Self::BadSetting {
                name,
                value,
                expected,
            } => write!(f, "setting {name}={value:?} is not a valid {expected}"),
            Self::PastTick { tick, next } => write!(
                f,
                "input scheduled for tick {tick}, but the next tick to run is {next}"
            ),
            Self::ZeroTickRate => f.write_str("tick rate must be positive"),
        }
    }
}

impl std::error::Error for SimError {}

/// `a, b, c`, or `none`.
pub(crate) fn name_list(names: &[&str]) -> String {
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}
