//! Recorded runs: the config, the length, every input by tick and state
//! checkpoints, as plain text that agents can read, diff and write by hand.
//!
//! ```text
//! keel-replay 1
//! seed 7
//! tick_hz 60
//! content levels-3
//! setting KEEL_SPEED 120
//! ticks 120
//! # tick, then +action (press) or -action (release), applied in order
//! check 0 3f1c9a0d52e8b714
//! 0 +right
//! check 60 a07b55e1c2d94f38
//! 60 -right +jump
//! 61 -jump
//! check 120 0c4de9f6173ab250
//! ```
//!
//! The first line names the format version. Header lines (`seed`,
//! `tick_hz` and `ticks` required; `content` and any number of `setting`
//! lines optional) come before the rest. Input lines are in tick order and
//! only name ticks before `ticks`. `check TICK HASH` lines are optional
//! [`Checkpoint`]s: the state hash after `TICK` ticks (before that tick's
//! input), in tick order, at most `ticks`. Playback reports the first one it
//! does not reproduce. Blank lines and lines starting with `#` are ignored.
//! `content` and setting values run verbatim to the end of the line, with
//! `\\`, `\n` and `\r` escaped.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::{Checkpoint, Edge, Session, SimConfig, SimError, Simulation};

/// The format version this build writes and reads.
const VERSION: &str = "1";

/// One input of a [`Replay`]: `edge` applied to `action` at the start of
/// tick `tick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedInput {
    pub tick: u64,
    pub action: String,
    pub edge: Edge,
}

/// A run that can be reproduced: its [`SimConfig`] (seed, tick rate,
/// settings, content revision), how many ticks it ran, its input and the
/// checkpoints playback must match.
///
/// Record one with [`Session::replay`], play it back with [`Replay::run`]
/// or [`Session::from_replay`]. Its text form is [`fmt::Display`] and
/// [`FromStr`] (see the [module docs](self)).
///
/// ```
/// use keel_core::{Replay, Session, SimConfig, Simulation, Setup, Tick};
///
/// #[derive(PartialEq, Debug)]
/// struct Walker { x: f32 }
///
/// impl Simulation for Walker {
///     const ACTIONS: &'static [&'static str] = &["left", "right"];
///     fn new(_: &mut Setup<'_>) -> Self { Walker { x: 0.0 } }
///     fn step(&mut self, tick: &mut Tick<'_>) {
///         self.x += tick.input.axis("left", "right") + tick.rng.next_f32();
///     }
/// }
///
/// let mut session = Session::<Walker>::new(SimConfig::new(3)).unwrap();
/// session.schedule(10, "right", keel_core::Edge::Press).unwrap();
/// session.run(30);
/// let text = session.replay().to_string();
///
/// let replay: Replay = text.parse().unwrap();
/// let again = replay.run::<Walker>().unwrap();
/// assert_eq!(again.sim(), session.sim());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    pub config: SimConfig,
    /// Ticks the run lasted. Playback runs ticks `0..ticks`.
    pub ticks: u64,
    /// In the order applied: by tick, then as recorded within a tick.
    pub inputs: Vec<RecordedInput>,
    /// State hashes to reproduce, by tick, at most one per tick.
    pub checkpoints: Vec<Checkpoint>,
}

impl Replay {
    /// A replay of `ticks` ticks with no input or checkpoints yet.
    pub fn new(config: SimConfig, ticks: u64) -> Self {
        Self {
            config,
            ticks,
            inputs: Vec::new(),
            checkpoints: Vec::new(),
        }
    }

    /// Adds a press of `action` at `tick`.
    pub fn press(self, tick: u64, action: impl Into<String>) -> Self {
        self.input(tick, action, Edge::Press)
    }

    /// Adds a release of `action` at `tick`.
    pub fn release(self, tick: u64, action: impl Into<String>) -> Self {
        self.input(tick, action, Edge::Release)
    }

    fn input(mut self, tick: u64, action: impl Into<String>, edge: Edge) -> Self {
        self.inputs.push(RecordedInput {
            tick,
            action: action.into(),
            edge,
        });
        self
    }

    /// Plays the replay back to its end and returns the session, to inspect
    /// the state or keep running.
    ///
    /// Fails with [`SimError::Diverged`] if a checkpoint does not match; to
    /// look at the state anyway, step a [`Session::from_replay`] yourself.
    pub fn run<S: Simulation>(&self) -> Result<Session<S>, SimError> {
        let mut session = Session::from_replay(self)?;
        session.run_until(self.ticks);
        match session.divergence() {
            Some(divergence) => Err(SimError::Diverged(divergence.clone())),
            None => Ok(session),
        }
    }

    /// The replay without checkpoints, e.g. to play an edited input back
    /// without failing on the state it changes.
    pub fn without_checkpoints(mut self) -> Self {
        self.checkpoints.clear();
        self
    }

    /// Fails unless the replay was recorded with content revision `current`
    /// (both `None` counts as equal). Old replays of changed content are
    /// expected to diverge, so play them back only after re-recording.
    pub fn check_content(&self, current: Option<&str>) -> Result<(), SimError> {
        if self.config.content() == current {
            Ok(())
        } else {
            Err(SimError::ContentMismatch {
                recorded: self.config.content().map(String::from),
                current: current.map(String::from),
            })
        }
    }
}

impl fmt::Display for Replay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let config = &self.config;
        writeln!(f, "keel-replay {VERSION}")?;
        writeln!(f, "seed {}", config.seed)?;
        writeln!(f, "tick_hz {}", config.tick_hz)?;
        if let Some(content) = config.content() {
            writeln!(f, "content {}", escape(content))?;
        }
        for (name, value) in config.settings() {
            writeln!(f, "setting {name} {}", escape(value))?;
        }
        writeln!(f, "ticks {}", self.ticks)?;
        // Each checkpoint goes before the input of its tick, which it
        // precedes.
        let mut checkpoints = self.checkpoints.iter().peekable();
        let mut inputs = self.inputs.iter().peekable();
        while let Some(&first) = inputs.peek() {
            let tick = first.tick;
            while let Some(c) = checkpoints.next_if(|c| c.tick <= tick) {
                writeln!(f, "check {c}")?;
            }
            write!(f, "{tick}")?;
            while let Some(input) = inputs.next_if(|i| i.tick == tick) {
                let sign = match input.edge {
                    Edge::Press => '+',
                    Edge::Release => '-',
                };
                write!(f, " {sign}{}", input.action)?;
            }
            writeln!(f)?;
        }
        for c in checkpoints {
            writeln!(f, "check {c}")?;
        }
        Ok(())
    }
}

impl FromStr for Replay {
    type Err = SimError;

    fn from_str(text: &str) -> Result<Self, SimError> {
        Parser::default().parse(text)
    }
}

#[derive(Default)]
struct Parser {
    seed: Option<u64>,
    tick_hz: Option<u32>,
    ticks: Option<u64>,
    content: Option<String>,
    settings: BTreeMap<String, String>,
    inputs: Vec<RecordedInput>,
    checkpoints: Vec<Checkpoint>,
    /// Tick of the last input line.
    last_tick: Option<u64>,
    /// Set at the first input or check line: no more headers after it.
    body: bool,
}

impl Parser {
    fn parse(mut self, text: &str) -> Result<Replay, SimError> {
        let mut versioned = false;
        let mut last_line = 0;
        for (index, line) in text.lines().enumerate() {
            let n = index + 1;
            last_line = n;
            let line = line.trim_start();
            if line.trim_end().is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |message: String| SimError::BadReplay { line: n, message };
            if !versioned {
                versioned = true;
                match line.trim_end().strip_prefix("keel-replay ") {
                    Some(VERSION) => continue,
                    Some(other) => {
                        return Err(fail(format!(
                            "replay format version {other:?} is not supported \
                             (this build reads {VERSION})"
                        )));
                    }
                    None => {
                        return Err(fail(format!(
                            "not a Keel replay: the first line must be \"keel-replay {VERSION}\""
                        )));
                    }
                }
            }
            if line.starts_with(|c: char| c.is_ascii_digit()) {
                self.input_line(line).map_err(&fail)?;
            } else if line.split_whitespace().next() == Some("check") {
                self.check_line(line).map_err(&fail)?;
            } else {
                self.header_line(line).map_err(fail)?;
            }
        }
        if !versioned {
            return Err(SimError::BadReplay {
                line: 1,
                message: format!("empty replay: expected \"keel-replay {VERSION}\""),
            });
        }
        let ticks = self.required().map_err(|message| SimError::BadReplay {
            line: last_line,
            message,
        })?;
        let mut config = SimConfig::new(self.seed.unwrap_or_default())
            .with_tick_hz(self.tick_hz.unwrap_or_default());
        if let Some(content) = self.content {
            config = config.with_content(content);
        }
        for (name, value) in self.settings {
            config = config.with_setting(name, value);
        }
        Ok(Replay {
            config,
            ticks,
            inputs: self.inputs,
            checkpoints: self.checkpoints,
        })
    }

    /// Checks the required headers are there and returns `ticks`.
    fn required(&self) -> Result<u64, String> {
        let missing = [
            ("seed N", self.seed.is_none()),
            ("tick_hz N", self.tick_hz.is_none()),
            ("ticks N", self.ticks.is_none()),
        ]
        .into_iter()
        .filter(|(_, missing)| *missing)
        .map(|(line, _)| format!("\"{line}\""))
        .collect::<Vec<_>>();
        match self.ticks {
            Some(ticks) if missing.is_empty() => Ok(ticks),
            _ => Err(format!(
                "missing {} (header lines go before the inputs)",
                missing.join(", ")
            )),
        }
    }

    fn header_line(&mut self, line: &str) -> Result<(), String> {
        if self.body {
            return Err(format!(
                "header line {line:?} after the inputs; headers go first"
            ));
        }
        let (key, rest) = line.split_once(' ').unwrap_or((line.trim_end(), ""));
        let once = |seen: bool| {
            if seen {
                Err(format!("duplicate \"{key}\" line"))
            } else {
                Ok(())
            }
        };
        match key {
            "seed" => {
                once(self.seed.is_some())?;
                self.seed = Some(number(rest, "seed")?);
            }
            "tick_hz" => {
                once(self.tick_hz.is_some())?;
                let hz = number(rest, "tick_hz")?;
                if hz == 0 {
                    return Err("tick_hz must be positive".into());
                }
                self.tick_hz = Some(hz);
            }
            "ticks" => {
                once(self.ticks.is_some())?;
                self.ticks = Some(number(rest, "ticks")?);
            }
            "content" => {
                once(self.content.is_some())?;
                self.content = Some(unescape(rest)?);
            }
            "setting" => {
                let (name, value) = rest.split_once(' ').unwrap_or((rest.trim_end(), ""));
                if name.is_empty() {
                    return Err("expected \"setting NAME VALUE\"".into());
                }
                if self.settings.contains_key(name) {
                    return Err(format!("setting {name} is set twice"));
                }
                self.settings.insert(name.into(), unescape(value)?);
            }
            other => {
                return Err(format!(
                    "unknown line {other:?} (expected seed, tick_hz, ticks, content, \
                     setting, check or an input line such as \"60 +jump -left\")"
                ));
            }
        }
        Ok(())
    }

    fn check_line(&mut self, line: &str) -> Result<(), String> {
        if !self.body {
            self.required()?;
            self.body = true;
        }
        let ticks = self.ticks.unwrap_or_default();
        let mut parts = line.split_whitespace().skip(1);
        let (Some(tick), Some(hash), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err("expected \"check TICK HASH\" (HASH in 16 hex digits)".into());
        };
        let tick: u64 = number(tick, "check tick")?;
        let hash = (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u64::from_str_radix(hash, 16).ok())
            .flatten()
            .ok_or_else(|| {
                format!("check {tick}: expected a hash of 16 hex digits, got {hash:?}")
            })?;
        if let Some(last) = self.checkpoints.last().filter(|c| c.tick >= tick) {
            return Err(format!(
                "check {tick} comes after check {}; checks must be in tick order, \
                 one per tick",
                last.tick
            ));
        }
        if tick > ticks {
            return Err(SimError::CheckpointAfterEnd { tick, ticks }.to_string());
        }
        self.checkpoints.push(Checkpoint { tick, hash });
        Ok(())
    }

    fn input_line(&mut self, line: &str) -> Result<(), String> {
        if !self.body {
            self.required()?;
            self.body = true;
        }
        let ticks = self.ticks.unwrap_or_default();
        let mut parts = line.split_whitespace();
        let tick: u64 = number(parts.next().unwrap_or_default(), "input tick")?;
        if let Some(last) = self.last_tick.filter(|&last| tick < last) {
            return Err(format!(
                "tick {tick} comes after tick {last}; input lines must be in tick order"
            ));
        }
        if tick >= ticks {
            return Err(SimError::InputAfterEnd { tick, ticks }.to_string());
        }
        let before = self.inputs.len();
        for part in parts {
            let edge = match part.chars().next() {
                Some('+') => Edge::Press,
                Some('-') => Edge::Release,
                _ => {
                    return Err(format!(
                        "expected +action or -action at tick {tick}, got {part:?}"
                    ));
                }
            };
            let action = &part[1..];
            if action.is_empty() {
                return Err(format!("missing action name after {part:?} at tick {tick}"));
            }
            self.inputs.push(RecordedInput {
                tick,
                action: action.into(),
                edge,
            });
        }
        if self.inputs.len() == before {
            return Err(format!(
                "tick {tick} has no inputs (expected e.g. \"{tick} +jump\")"
            ));
        }
        self.last_tick = Some(tick);
        Ok(())
    }
}

fn number<T: FromStr>(s: &str, what: &str) -> Result<T, String> {
    s.trim().parse().map_err(|_| {
        format!(
            "{what}: expected a non-negative integer, got {:?}",
            s.trim()
        )
    })
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            other => {
                let got = other.map_or("end of line".into(), |c| format!("\\{c}"));
                return Err(format!(
                    "bad escape {got} in {s:?} (only \\\\, \\n and \\r are escapes)"
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(text: &str) -> String {
        text.parse::<Replay>().unwrap_err().to_string()
    }

    #[test]
    fn writes_and_reads_the_text_form() {
        let replay = Replay::new(
            SimConfig::new(7)
                .with_tick_hz(30)
                .with_content("levels 3")
                .with_setting("B", "two words")
                .with_setting("A", "x\\y\nz"),
            90,
        )
        .press(0, "right")
        .release(60, "right")
        .press(60, "jump")
        .release(60, "jump");
        let text = replay.to_string();
        assert_eq!(
            text,
            "keel-replay 1\nseed 7\ntick_hz 30\ncontent levels 3\n\
             setting A x\\\\y\\nz\nsetting B two words\nticks 90\n\
             0 +right\n60 -right +jump -jump\n"
        );
        assert_eq!(text.parse::<Replay>().unwrap(), replay);
    }

    #[test]
    fn checkpoints_go_before_the_input_of_their_tick() {
        let mut replay = Replay::new(SimConfig::new(1), 120)
            .press(0, "right")
            .release(60, "right")
            .press(90, "jump");
        replay.checkpoints = [0, 60, 120]
            .map(|tick| Checkpoint {
                tick,
                hash: tick * 0x0101,
            })
            .to_vec();
        let text = replay.to_string();
        assert_eq!(
            text,
            "keel-replay 1\nseed 1\ntick_hz 60\nticks 120\n\
             check 0 0000000000000000\n0 +right\n\
             check 60 0000000000003c3c\n60 -right\n90 +jump\n\
             check 120 0000000000007878\n"
        );
        assert_eq!(text.parse::<Replay>().unwrap(), replay);
        // Hex digits in either case; checks may come right after the headers.
        let upper: Replay =
            "keel-replay 1\nseed 1\ntick_hz 60\nticks 1\ncheck 1 00000000DEADBEEF\n"
                .parse()
                .unwrap();
        assert_eq!(upper.checkpoints[0].hash, 0xdead_beef);
        assert!(replay.without_checkpoints().checkpoints.is_empty());
    }

    #[test]
    fn a_replay_without_input_or_content_is_four_lines() {
        let replay = Replay::new(SimConfig::new(0), 5);
        assert_eq!(
            replay.to_string(),
            "keel-replay 1\nseed 0\ntick_hz 60\nticks 5\n"
        );
        assert_eq!(replay.to_string().parse::<Replay>().unwrap(), replay);
    }

    #[test]
    fn accepts_comments_blank_lines_crlf_and_split_ticks() {
        let replay: Replay = "# made by hand\r\n\r\nkeel-replay 1\r\nticks 10\r\nseed 1\r\n\
                              tick_hz 60\r\nsetting EMPTY\r\n  # walk\r\n2 +right\r\n2 +up\r\n9   -right\r\n"
            .parse()
            .unwrap();
        assert_eq!(replay.ticks, 10);
        assert_eq!(replay.config.setting("EMPTY"), Some(""));
        assert_eq!(
            replay,
            Replay::new(SimConfig::new(1).with_setting("EMPTY", ""), 10)
                .press(2, "right")
                .press(2, "up")
                .release(9, "right")
        );
    }

    #[test]
    fn reports_the_line_of_each_problem() {
        assert_eq!(bad(""), "line 1: empty replay: expected \"keel-replay 1\"");
        assert_eq!(
            bad("seed 1\n"),
            "line 1: not a Keel replay: the first line must be \"keel-replay 1\""
        );
        assert_eq!(
            bad("keel-replay 2\n"),
            "line 1: replay format version \"2\" is not supported (this build reads 1)"
        );
        let head = "keel-replay 1\nseed 1\ntick_hz 60\nticks 10\n";
        assert_eq!(
            bad("keel-replay 1\nseed 1\n0 +a\n"),
            "line 3: missing \"tick_hz N\", \"ticks N\" (header lines go before the inputs)"
        );
        assert_eq!(
            bad("keel-replay 1\nseed 1\n"),
            "line 2: missing \"tick_hz N\", \"ticks N\" (header lines go before the inputs)"
        );
        assert_eq!(
            bad(&format!("{head}seed 2\n")),
            "line 5: duplicate \"seed\" line"
        );
        assert_eq!(
            bad("keel-replay 1\nseed -1\n"),
            "line 2: seed: expected a non-negative integer, got \"-1\""
        );
        assert_eq!(
            bad("keel-replay 1\ntick_hz 0\n"),
            "line 2: tick_hz must be positive"
        );
        assert!(bad(&format!("{head}speed 3\n")).starts_with("line 5: unknown line \"speed\""));
        assert_eq!(
            bad(&format!("{head}5 +a\n3 +b\n")),
            "line 6: tick 3 comes after tick 5; input lines must be in tick order"
        );
        assert_eq!(
            bad(&format!("{head}10 +a\n")),
            "line 5: input at tick 10 is never applied: the replay ends after 10 ticks"
        );
        assert_eq!(
            bad(&format!("{head}1 jump\n")),
            "line 5: expected +action or -action at tick 1, got \"jump\""
        );
        assert_eq!(
            bad(&format!("{head}1 +\n")),
            "line 5: missing action name after \"+\" at tick 1"
        );
        assert_eq!(
            bad(&format!("{head}1\n")),
            "line 5: tick 1 has no inputs (expected e.g. \"1 +jump\")"
        );
        assert_eq!(
            bad(&format!("{head}1 +a\nseed 3\n")),
            "line 6: header line \"seed 3\" after the inputs; headers go first"
        );
        assert_eq!(
            bad(&format!("{head}setting A x\\ty\n")),
            "line 5: bad escape \\t in \"x\\\\ty\" (only \\\\, \\n and \\r are escapes)"
        );
        assert_eq!(
            bad(&format!("{head}setting A 1\nsetting A 2\n")),
            "line 6: setting A is set twice"
        );
        assert_eq!(
            bad(&format!("{head}check 5\n")),
            "line 5: expected \"check TICK HASH\" (HASH in 16 hex digits)"
        );
        assert_eq!(
            bad(&format!("{head}check 5 abc\n")),
            "line 5: check 5: expected a hash of 16 hex digits, got \"abc\""
        );
        assert_eq!(
            bad(&format!("{head}check 11 0000000000000000\n")),
            "line 5: checkpoint at tick 11 is never reached: the replay ends after 10 ticks"
        );
        let zero = "0000000000000000";
        assert_eq!(
            bad(&format!("{head}check 5 {zero}\ncheck 5 {zero}\n")),
            "line 6: check 5 comes after check 5; checks must be in tick order, one per tick"
        );
        assert_eq!(
            bad(&format!("{head}check 0 {zero}\nseed 2\n")),
            "line 6: header line \"seed 2\" after the inputs; headers go first"
        );
        assert_eq!(
            bad(&format!("keel-replay 1\nseed 1\ncheck 0 {zero}\n")),
            "line 3: missing \"tick_hz N\", \"ticks N\" (header lines go before the inputs)"
        );
    }

    #[test]
    fn content_must_match() {
        let replay = Replay::new(SimConfig::new(0).with_content("r2"), 1);
        assert!(replay.check_content(Some("r2")).is_ok());
        assert_eq!(
            replay.check_content(Some("r3")).unwrap_err().to_string(),
            "replay was recorded with content \"r2\" but content \"r3\" is loaded"
        );
        assert_eq!(
            replay.check_content(None).unwrap_err().to_string(),
            "replay was recorded with content \"r2\" but content none is loaded"
        );
        assert!(
            Replay::new(SimConfig::new(0), 1)
                .check_content(None)
                .is_ok()
        );
    }
}
