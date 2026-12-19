//! Stable error codes and short diagnostics shared by every Keel tool.
//!
//! Every failure a Keel run or command reports has a [`Code`] such as
//! `E402`. Codes never change meaning; messages may be reworded. The
//! hundreds digit is the category, and the category decides the process
//! exit status ([`Code::exit_status`]):
//!
//! | Codes | Category | Exit |
//! | --- | --- | ---: |
//! | `E1xx` | command-line usage | 2 |
//! | `E2xx` | game definition: actions, settings, sounds, asset names, the build | 3 |
//! | `E3xx` | input files: replays, scenarios, state field names, sprite sheets, sounds, `keel.verify`, bench tasks | 3 |
//! | `E4xx` | a check failed: an expectation, a checkpoint, a panic, acceptance | 1 |
//! | `E5xx` | environment: display, GPU, time, files, tools, browser, agent | 4 |
//!
//! `docs/diagnostics.md` lists every code with what to do about it.

use std::fmt;

/// A stable diagnostic code, shown as `E` and three digits (`E402`), also
/// in `Debug` output such as a failed `unwrap`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Code(u16);

impl Code {
    /// An option or command that does not exist.
    pub const UNKNOWN_OPTION: Code = Code(101);
    /// An option without its value, or with a value that does not parse.
    pub const BAD_OPTION_VALUE: Code = Code(102);
    /// Options that cannot be used together, or not on this platform.
    pub const OPTION_CONFLICT: Code = Code(103);
    /// `keel new` into a directory that is not empty.
    pub const DESTINATION_EXISTS: Code = Code(104);

    /// More actions declared than [`crate::MAX_ACTIONS`].
    pub const TOO_MANY_ACTIONS: Code = Code(201);
    /// An empty action name or one with whitespace.
    pub const BAD_ACTION_NAME: Code = Code(202);
    /// An action declared twice.
    pub const DUPLICATE_ACTION: Code = Code(203);
    /// An action name the simulation does not declare.
    pub const UNKNOWN_ACTION: Code = Code(204);
    /// A setting the simulation does not declare.
    pub const UNDECLARED_SETTING: Code = Code(205);
    /// A setting value that does not parse.
    pub const BAD_SETTING: Code = Code(206);
    /// Input scheduled for a tick that has already run.
    pub const PAST_TICK: Code = Code(207);
    /// A tick rate of zero.
    pub const ZERO_TICK_RATE: Code = Code(208);
    /// The game does not build (`keel web build`).
    pub const BUILD_FAILED: Code = Code(209);
    /// A sprite sheet or clip name the game's assets do not have.
    pub const UNKNOWN_ASSET: Code = Code(210);
    /// Pointer input for a pointer number past [`crate::MAX_POINTERS`] or
    /// at a position that is not finite.
    pub const BAD_POINTER: Code = Code(211);
    /// `Simulation::SOUNDS` with an invalid name, a name declared twice or
    /// more than [`crate::sound::MAX_SOUNDS`]; or a game that loads a sound
    /// twice.
    pub const BAD_SOUND_NAME: Code = Code(212);
    /// A sound name the simulation does not declare (`tick.play`, a sound
    /// file, `@sound.NAME`), or a declared sound the game does not load.
    pub const UNKNOWN_SOUND: Code = Code(213);

    /// A replay, scenario or build output that cannot be read.
    pub const READ_FAILED: Code = Code(301);
    /// A replay file that does not parse.
    pub const BAD_REPLAY: Code = Code(302);
    /// A scenario that does not parse or an expectation that cannot be checked.
    pub const BAD_SCENARIO: Code = Code(303);
    /// A replay or scenario made for other game content.
    pub const CONTENT_MISMATCH: Code = Code(304);
    /// Input at or after the end of a replay.
    pub const INPUT_AFTER_END: Code = Code(305);
    /// A replay checkpoint after its end.
    pub const CHECK_AFTER_END: Code = Code(306);
    /// A state field name that matches no registered field.
    pub const UNKNOWN_FIELD: Code = Code(307);
    /// A `keel.verify` file that is missing or does not parse.
    pub const BAD_VERIFY: Code = Code(308);
    /// A `keel bench` task that is incomplete or whose setup does not apply.
    pub const BAD_TASK: Code = Code(309);
    /// An agent session log that cannot be read as a trace.
    pub const BAD_SESSION: Code = Code(310);
    /// An asset that does not load: an image that does not decode, a
    /// sprite sheet whose image or metadata is invalid, or a sound that is
    /// not a WAV file Keel plays.
    pub const BAD_ASSET: Code = Code(311);
    /// `keel image compare`: a PNG that does not decode, images of different
    /// sizes, or a region that is empty or outside the image.
    pub const BAD_IMAGE: Code = Code(312);
    pub const BAD_BALANCE: Code = Code(313);
    /// A missing state snapshot, malformed report or incompatible pair for `keel inspect`.
    pub const BAD_REPORT: Code = Code(314);

    /// A replay or scenario checkpoint did not match: the run diverged.
    pub const DIVERGED: Code = Code(401);
    /// A scenario expectation did not hold.
    pub const EXPECT_FAILED: Code = Code(402);
    /// The simulation panicked.
    pub const PANICKED: Code = Code(403);
    /// A `keel verify` check exited unsuccessfully without a Keel report.
    pub const CHECK_FAILED: Code = Code(404);
    /// An agent's result failed a `keel bench` task's acceptance checks.
    pub const REJECTED: Code = Code(405);
    /// A `keel bench` task's acceptance accepted a wrong solution or its
    /// starting state, or rejected its reference solution.
    pub const WEAK_ACCEPTANCE: Code = Code(406);
    /// `keel image compare`: pixels differ by more than the tolerance.
    pub const IMAGE_MISMATCH: Code = Code(407);
    pub const UI_BOUNDS: Code = Code(408);

    /// No display, or the event loop could not start.
    pub const NO_DISPLAY: Code = Code(501);
    /// The window could not be created.
    pub const WINDOW_FAILED: Code = Code(502);
    /// No GPU adapter.
    pub const NO_ADAPTER: Code = Code(503);
    /// The GPU failed: device, surface, validation, memory or readback.
    pub const GPU_FAILED: Code = Code(504);
    /// The run did not finish in time.
    pub const TIMED_OUT: Code = Code(505);
    /// A file or directory could not be written.
    pub const WRITE_FAILED: Code = Code(506);
    /// A required tool is missing or the wrong version.
    pub const MISSING_TOOL: Code = Code(507);
    /// The browser or the page failed.
    pub const BROWSER_FAILED: Code = Code(508);
    /// The agent `keel bench` ran failed or left no session log.
    pub const AGENT_FAILED: Code = Code(509);
    /// Benchmark memory limits could not be applied or the scope stopped.
    pub const BENCH_SCOPE: Code = Code(510);
    /// `keel bench run --max-tokens`: the agent's session passed the token
    /// ceiling and was stopped.
    pub const TOKEN_LIMIT: Code = Code(511);

    /// Every code, in order.
    pub const ALL: &'static [Code] = &[
        Self::UNKNOWN_OPTION,
        Self::BAD_OPTION_VALUE,
        Self::OPTION_CONFLICT,
        Self::DESTINATION_EXISTS,
        Self::TOO_MANY_ACTIONS,
        Self::BAD_ACTION_NAME,
        Self::DUPLICATE_ACTION,
        Self::UNKNOWN_ACTION,
        Self::UNDECLARED_SETTING,
        Self::BAD_SETTING,
        Self::PAST_TICK,
        Self::ZERO_TICK_RATE,
        Self::BUILD_FAILED,
        Self::UNKNOWN_ASSET,
        Self::BAD_POINTER,
        Self::BAD_SOUND_NAME,
        Self::UNKNOWN_SOUND,
        Self::READ_FAILED,
        Self::BAD_REPLAY,
        Self::BAD_SCENARIO,
        Self::CONTENT_MISMATCH,
        Self::INPUT_AFTER_END,
        Self::CHECK_AFTER_END,
        Self::UNKNOWN_FIELD,
        Self::BAD_VERIFY,
        Self::BAD_TASK,
        Self::BAD_SESSION,
        Self::BAD_ASSET,
        Self::BAD_IMAGE,
        Self::BAD_BALANCE,
        Self::BAD_REPORT,
        Self::DIVERGED,
        Self::EXPECT_FAILED,
        Self::PANICKED,
        Self::CHECK_FAILED,
        Self::REJECTED,
        Self::WEAK_ACCEPTANCE,
        Self::IMAGE_MISMATCH,
        Self::UI_BOUNDS,
        Self::NO_DISPLAY,
        Self::WINDOW_FAILED,
        Self::NO_ADAPTER,
        Self::GPU_FAILED,
        Self::TIMED_OUT,
        Self::WRITE_FAILED,
        Self::MISSING_TOOL,
        Self::BROWSER_FAILED,
        Self::AGENT_FAILED,
        Self::BENCH_SCOPE,
        Self::TOKEN_LIMIT,
    ];

    /// The number, e.g. 402 for `E402`.
    pub const fn number(self) -> u16 {
        self.0
    }

    /// The exit status of a process that fails with this code: 1 when a
    /// check failed, 2 for usage, 3 for a bad game or input file, 4 when
    /// the environment is at fault.
    pub const fn exit_status(self) -> u8 {
        match self.0 / 100 {
            1 => 2,
            2 | 3 => 3,
            5 => 4,
            _ => 1,
        }
    }

    /// Reads a code written as `E402`. Only known codes parse.
    pub fn parse(text: &str) -> Option<Code> {
        let number: u16 = text.strip_prefix('E')?.parse().ok()?;
        Self::ALL.iter().copied().find(|c| c.0 == number)
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "E{:03}", self.0)
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// A failure with its code. Displays as the message alone; [`Diagnostic::line`]
/// is the one-line form tools print to stderr.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    pub code: Code,
    pub message: String,
}

impl Diagnostic {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// `error[E402]: walk.scenario:9: expected x = 3 at tick 60, got 2`.
    pub fn line(&self) -> String {
        format!("error[{}]: {}", self.code, self.message)
    }

    /// The same diagnostic with `context: ` in front of the message.
    pub fn context(mut self, context: impl fmt::Display) -> Self {
        self.message = format!("{context}: {}", self.message);
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Diagnostic {}

impl From<crate::SimError> for Diagnostic {
    fn from(err: crate::SimError) -> Self {
        Self::new(err.code(), err.to_string())
    }
}

/// The candidate closest to a misspelt `name`, if one is close enough to be
/// a likely typo: at most one edit for short names, a third of the length
/// for longer ones. Case is ignored; ties go to the earlier candidate.
pub fn suggest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let name = name.to_lowercase();
    let limit = (name.chars().count() / 3).max(1);
    candidates
        .into_iter()
        .filter(|c| !c.is_empty())
        .map(|c| (edit_distance(&name, &c.to_lowercase()), c))
        .filter(|&(d, _)| d > 0 && d <= limit)
        .min_by_key(|&(d, _)| d)
        .map(|(_, c)| c)
}

/// `; did you mean "x"?`, or nothing.
pub(crate) fn did_you_mean(suggestion: Option<&str>) -> String {
    suggestion.map_or_else(String::new, |s| format!("; did you mean {s:?}?"))
}

/// Edits (insert, delete, substitute, swap two neighbours) from `a` to `b`.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // Rows i-2, i-1 and i of the distance table.
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                current[j] = current[j].min(before[j - 2] + 1);
            }
        }
        std::mem::swap(&mut before, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_ordered_and_parse_back() {
        for pair in Code::ALL.windows(2) {
            assert!(pair[0] < pair[1], "{} before {}", pair[0], pair[1]);
        }
        for &code in Code::ALL {
            assert_eq!(Code::parse(&code.to_string()), Some(code));
        }
        assert_eq!(Code::EXPECT_FAILED.to_string(), "E402");
        assert_eq!(format!("{:?}", Code::EXPECT_FAILED), "E402");
        assert_eq!(Code::parse("E999"), None);
        assert_eq!(Code::parse("402"), None);
    }

    #[test]
    fn exit_status_follows_the_category() {
        let status = |c: Code| c.exit_status();
        assert_eq!(status(Code::UNKNOWN_OPTION), 2);
        assert_eq!(status(Code::UNKNOWN_ACTION), 3);
        assert_eq!(status(Code::BAD_REPLAY), 3);
        assert_eq!(status(Code::EXPECT_FAILED), 1);
        assert_eq!(status(Code::DIVERGED), 1);
        assert_eq!(status(Code::NO_ADAPTER), 4);
    }

    #[test]
    fn suggests_close_names_only() {
        let names = ["left", "right", "up", "down", "jump"];
        assert_eq!(suggest("rigth", names), Some("right"));
        assert_eq!(suggest("Jmup", names), Some("jump"));
        assert_eq!(suggest("dwn", names), Some("down"));
        assert_eq!(suggest("fire", names), None);
        assert_eq!(suggest("right", names), None);
        assert_eq!(suggest("--tick", ["--ticks", "--seed"]), Some("--ticks"));
        assert_eq!(
            suggest("player.hpp", ["player.hp", "player.x"]),
            Some("player.hp")
        );
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("ab", "ba"), 1);
    }

    #[test]
    fn diagnostic_line() {
        let d = Diagnostic::new(Code::BAD_REPLAY, "x").context("a.replay:3");
        assert_eq!(d.line(), "error[E302]: a.replay:3: x");
        assert_eq!(d.to_string(), "a.replay:3: x");
    }
}
