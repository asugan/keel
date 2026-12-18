use std::fmt;

use crate::diag::{Code, did_you_mean};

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
        /// The declared name `name` is probably a typo of.
        suggestion: Option<String>,
    },
    /// A setting was passed or read that `Simulation::SETTINGS` does not
    /// declare. Declaring settings is what lets replays record all of them.
    UndeclaredSetting {
        name: String,
        declared: String,
        suggestion: Option<String>,
    },
    BadSetting {
        name: String,
        value: String,
        expected: &'static str,
    },
    /// `Simulation::SOUNDS` with too many names, an invalid one or one
    /// declared twice; also a game that loads a sound twice.
    BadSounds(String),
    /// A sound name the simulation does not declare.
    UnknownSound {
        name: String,
        declared: String,
        suggestion: Option<String>,
    },
    /// Pointer input with a pointer number of [`crate::MAX_POINTERS`] or
    /// more, or a position that is not finite.
    BadPointer(String),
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
    /// A replay recorded, or a scenario written, for different game content
    /// than is loaded now.
    ContentMismatch {
        recorded: Option<String>,
        current: Option<String>,
        /// `true` for a scenario, `false` for a replay.
        scenario: bool,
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
    /// earliest, with its line (0 when built in code), tick and value.
    ExpectFailed {
        line: usize,
        message: String,
    },
    /// A state field pattern that matches no registered field.
    UnknownField {
        name: String,
        /// The registered names, shortened.
        fields: String,
        /// The registered field or group `name` is probably a typo of.
        suggestion: Option<String>,
    },
}

impl SimError {
    /// The stable code of this kind of error (see [`Code`]).
    pub fn code(&self) -> Code {
        match self {
            Self::TooManyActions(_) => Code::TOO_MANY_ACTIONS,
            Self::InvalidActionName(_) => Code::BAD_ACTION_NAME,
            Self::DuplicateAction(_) => Code::DUPLICATE_ACTION,
            Self::UnknownAction { .. } => Code::UNKNOWN_ACTION,
            Self::UndeclaredSetting { .. } => Code::UNDECLARED_SETTING,
            Self::BadSetting { .. } => Code::BAD_SETTING,
            Self::BadPointer(_) => Code::BAD_POINTER,
            Self::BadSounds(_) => Code::BAD_SOUND_NAME,
            Self::UnknownSound { .. } => Code::UNKNOWN_SOUND,
            Self::PastTick { .. } => Code::PAST_TICK,
            Self::ZeroTickRate => Code::ZERO_TICK_RATE,
            Self::BadReplay { .. } => Code::BAD_REPLAY,
            Self::InputAfterEnd { .. } => Code::INPUT_AFTER_END,
            Self::ContentMismatch { .. } => Code::CONTENT_MISMATCH,
            Self::CheckpointAfterEnd { .. } => Code::CHECK_AFTER_END,
            Self::Diverged(_) => Code::DIVERGED,
            Self::BadScenario { .. } => Code::BAD_SCENARIO,
            Self::ExpectFailed { .. } => Code::EXPECT_FAILED,
            Self::UnknownField { .. } => Code::UNKNOWN_FIELD,
        }
    }

    /// The line of the replay or scenario text the error is about, when
    /// the error carries one (see [`crate::replay::locate`] for the rest).
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::BadReplay { line, .. }
            | Self::BadScenario { line, .. }
            | Self::ExpectFailed { line, .. } => Some(*line).filter(|&l| l > 0),
            _ => None,
        }
    }

    /// The message without its `line N: ` prefix, for callers that show
    /// the line their own way (`walk.scenario:9: ...`).
    pub fn detail(&self) -> String {
        match self {
            Self::BadReplay { message, .. }
            | Self::BadScenario { message, .. }
            | Self::ExpectFailed { message, .. } => message.clone(),
            other => other.to_string(),
        }
    }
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
                "invalid action name {name:?} (must be non-empty, without whitespace or \"@\", \
                 and not \"pointer\" or \"pointerN\", which name pointers)"
            ),
            Self::DuplicateAction(name) => write!(f, "action {name:?} declared twice"),
            Self::UnknownAction {
                name,
                declared,
                suggestion,
            } => write!(
                f,
                "unknown action {name:?}{} (declared: {declared})",
                did_you_mean(suggestion.as_deref())
            ),
            Self::UndeclaredSetting {
                name,
                declared,
                suggestion,
            } => write!(
                f,
                "undeclared setting {name:?}{} (declared: {declared})",
                did_you_mean(suggestion.as_deref())
            ),
            Self::BadSetting {
                name,
                value,
                expected,
            } => write!(f, "setting {name}={value:?} is not a valid {expected}"),
            Self::BadPointer(message) | Self::BadSounds(message) => f.write_str(message),
            Self::UnknownSound {
                name,
                declared,
                suggestion,
            } => write!(
                f,
                "unknown sound {name:?}{} (declared: {declared})",
                did_you_mean(suggestion.as_deref())
            ),
            Self::PastTick { tick, next } => write!(
                f,
                "input scheduled for tick {tick}, but the next tick to run is {next}"
            ),
            Self::ZeroTickRate => f.write_str("tick rate must be positive"),
            Self::InputAfterEnd { tick, ticks } => write!(
                f,
                "input at tick {tick} is never applied: the replay ends after {ticks} ticks"
            ),
            Self::ContentMismatch {
                recorded,
                current,
                scenario,
            } => {
                let rev =
                    |r: &Option<String>| r.as_deref().map_or("none".into(), |r| format!("{r:?}"));
                let what = if *scenario {
                    "scenario is for"
                } else {
                    "replay was recorded with"
                };
                write!(
                    f,
                    "{what} content {} but content {} is loaded",
                    rev(recorded),
                    rev(current)
                )
            }
            Self::CheckpointAfterEnd { tick, ticks } => write!(
                f,
                "checkpoint at tick {tick} is never reached: the replay ends after {ticks} ticks"
            ),
            Self::Diverged(divergence) => divergence.fmt(f),
            Self::BadReplay { line, message }
            | Self::BadScenario { line, message }
            | Self::ExpectFailed { line, message } => {
                if *line > 0 {
                    write!(f, "line {line}: ")?;
                }
                f.write_str(message)
            }
            Self::UnknownField {
                name,
                fields,
                suggestion,
            } => write!(
                f,
                "unknown state field {name:?}{} (fields: {fields})",
                did_you_mean(suggestion.as_deref())
            ),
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
