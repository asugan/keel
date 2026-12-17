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
    /// A replay text that does not parse. `line` counts from 1.
    BadReplay {
        line: usize,
        message: String,
    },
    /// A replay input that would never be applied: replays run ticks
    /// `0..ticks`.
    InputAfterEnd {
        tick: u64,
        ticks: u64,
    },
    /// A replay recorded with different game content than is loaded now.
    ContentMismatch {
        recorded: Option<String>,
        current: Option<String>,
    },
    /// A replay checkpoint for a tick the replay never reaches.
    CheckpointAfterEnd {
        tick: u64,
        ticks: u64,
    },
    /// Playing a replay back did not reproduce its checkpoints.
    Diverged(crate::Divergence),
    /// A scenario that does not parse, or an expectation that cannot be
    /// checked (unknown field, incomparable value). `line` counts from 1;
    /// 0 when there is no line (a scenario built in code).
    BadScenario {
        line: usize,
        message: String,
    },
    /// A scenario expectation that did not hold, or was not reached: the
    /// earliest, with its line, tick and value.
    ExpectFailed(String),
    /// A state field pattern that matches no registered field.
    UnknownField {
        name: String,
        /// The registered names, shortened.
        fields: String,
    },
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
            Self::BadReplay { line: 0, message } => f.write_str(message),
            Self::BadReplay { line, message } => write!(f, "line {line}: {message}"),
            Self::InputAfterEnd { tick, ticks } => write!(
                f,
                "input at tick {tick} is never applied: the replay ends after {ticks} ticks"
            ),
            Self::ContentMismatch { recorded, current } => {
                let rev =
                    |r: &Option<String>| r.as_deref().map_or("none".into(), |r| format!("{r:?}"));
                write!(
                    f,
                    "replay was recorded with content {} but content {} is loaded",
                    rev(recorded),
                    rev(current)
                )
            }
            Self::CheckpointAfterEnd { tick, ticks } => write!(
                f,
                "checkpoint at tick {tick} is never reached: the replay ends after {ticks} ticks"
            ),
            Self::Diverged(divergence) => divergence.fmt(f),
            Self::BadScenario { line: 0, message } => f.write_str(message),
            Self::BadScenario { line, message } => write!(f, "line {line}: {message}"),
            Self::ExpectFailed(message) => f.write_str(message),
            Self::UnknownField { name, fields } => {
                write!(f, "unknown state field {name:?} (fields: {fields})")
            }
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
