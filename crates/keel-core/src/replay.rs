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
//! 90 +pointer@240,135
//! 91 pointer@252.5,130
//! 95 -pointer
//! check 120 0c4de9f6173ab250
//! ```
//!
//! The first line names the format version. Header lines (`seed`,
//! `tick_hz` and `ticks` required; `content` and any number of `setting`
//! lines optional) come before the rest. Input lines are in tick order and
//! only name ticks before `ticks`. Pointers go down with `+pointer@X,Y`
//! (in the game's units), move with `pointer@X,Y` and go up with
//! `-pointer`; `pointer1`, `pointer2`, … are the other pointers (fingers).
//! `check TICK HASH` lines are optional
//! [`Checkpoint`]s: the state hash after `TICK` ticks (before that tick's
//! input), in tick order, at most `ticks`. Playback reports the first one it
//! does not reproduce. Blank lines and lines starting with `#` are ignored.
//! `content` and setting values run verbatim to the end of the line, with
//! `\\`, `\n` and `\r` escaped.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::input::{pointer_name, pointer_number};
use crate::scenario::{Expect, RawExpect};
use crate::{
    Checkpoint, Edge, MAX_POINTERS, PointerEvent, Session, SimConfig, SimError, Simulation,
};

/// The format version this build writes and reads.
const VERSION: &str = "1";

/// First words of non-input lines; the last only in scenarios.
const KEYWORDS: &[&str] = &[
    "seed", "tick_hz", "ticks", "content", "setting", "check", "expect",
];

/// One input of a [`Replay`]: `edge` applied to `action` at the start of
/// tick `tick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedInput {
    pub tick: u64,
    pub action: String,
    pub edge: Edge,
}

/// One pointer input of a [`Replay`]: `event` for pointer `pointer` at the
/// start of tick `tick`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedPointer {
    pub tick: u64,
    /// `0..MAX_POINTERS`.
    pub pointer: u8,
    pub event: PointerEvent,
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
#[derive(Debug, Clone, PartialEq)]
pub struct Replay {
    pub config: SimConfig,
    /// Ticks the run lasted. Playback runs ticks `0..ticks`.
    pub ticks: u64,
    /// In the order applied: by tick, then as recorded within a tick.
    pub inputs: Vec<RecordedInput>,
    /// Pointer input, in the order applied like `inputs`. Within a tick,
    /// actions and pointers do not affect each other, so the two lists
    /// need no common order.
    pub pointers: Vec<RecordedPointer>,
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
            pointers: Vec::new(),
            checkpoints: Vec::new(),
        }
    }

    /// Adds `event` for pointer `pointer` at `tick`, after the pointer
    /// input already there.
    pub fn pointer(mut self, tick: u64, pointer: u8, event: PointerEvent) -> Self {
        let at = self.pointers.partition_point(|p| p.tick <= tick);
        self.pointers.insert(
            at,
            RecordedPointer {
                tick,
                pointer,
                event,
            },
        );
        self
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
                scenario: false,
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
        write_content(f, config.content(), config.settings())?;
        writeln!(f, "ticks {}", self.ticks)?;
        write_body(f, &self.inputs, &self.pointers, &self.checkpoints)
    }
}

/// The `content` and `setting` header lines.
pub(crate) fn write_content<'a>(
    f: &mut fmt::Formatter<'_>,
    content: Option<&str>,
    settings: impl Iterator<Item = (&'a str, &'a str)>,
) -> fmt::Result {
    if let Some(content) = content {
        writeln!(f, "content {}", escape(content))?;
    }
    for (name, value) in settings {
        writeln!(f, "setting {name} {}", escape(value))?;
    }
    Ok(())
}

/// Input and `check` lines, each checkpoint before the input of its tick,
/// which it precedes. A tick's actions come before its pointers.
pub(crate) fn write_body(
    f: &mut fmt::Formatter<'_>,
    inputs: &[RecordedInput],
    pointers: &[RecordedPointer],
    checkpoints: &[Checkpoint],
) -> fmt::Result {
    let mut checkpoints = checkpoints.iter().peekable();
    let mut inputs = inputs.iter().peekable();
    let mut pointers = pointers.iter().peekable();
    loop {
        let next = [
            inputs.peek().map(|i| i.tick),
            pointers.peek().map(|p| p.tick),
        ];
        let Some(tick) = next.into_iter().flatten().min() else {
            break;
        };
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
        while let Some(p) = pointers.next_if(|p| p.tick == tick) {
            let name = pointer_name(p.pointer);
            match p.event {
                PointerEvent::Down([x, y]) => write!(f, " +{name}@{x},{y}")?,
                PointerEvent::Move([x, y]) => write!(f, " {name}@{x},{y}")?,
                PointerEvent::Up => write!(f, " -{name}")?,
            }
        }
        writeln!(f)?;
    }
    for c in checkpoints {
        writeln!(f, "check {c}")?;
    }
    Ok(())
}

impl FromStr for Replay {
    type Err = SimError;

    fn from_str(text: &str) -> Result<Self, SimError> {
        let parsed = Parser::new(Kind::Replay).parse(text)?;
        let mut config = SimConfig::new(parsed.seed.unwrap_or_default())
            .with_tick_hz(parsed.tick_hz.unwrap_or_default());
        if let Some(content) = parsed.content {
            config = config.with_content(content);
        }
        for (name, value) in parsed.settings {
            config = config.with_setting(name, value);
        }
        Ok(Replay {
            config,
            ticks: parsed.ticks,
            inputs: parsed.inputs,
            pointers: parsed.pointers,
            checkpoints: parsed.checkpoints,
        })
    }
}

/// Which text format a [`Parser`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Replay,
    Scenario,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Replay => "replay",
            Self::Scenario => "scenario",
        }
    }

    fn error(self, line: usize, message: String) -> SimError {
        match self {
            Self::Replay => SimError::BadReplay { line, message },
            Self::Scenario => SimError::BadScenario { line, message },
        }
    }
}

/// The contents of a replay or scenario file.
pub(crate) struct Parsed {
    pub seed: Option<u64>,
    pub tick_hz: Option<u32>,
    pub ticks: u64,
    pub content: Option<String>,
    pub settings: BTreeMap<String, String>,
    pub inputs: Vec<RecordedInput>,
    pub pointers: Vec<RecordedPointer>,
    pub checkpoints: Vec<Checkpoint>,
    pub expects: Vec<Expect>,
}

/// Reads replays and scenarios: the same lines, except that a scenario's
/// `seed`, `tick_hz` and `ticks` are optional and it has `expect` lines.
pub(crate) struct Parser {
    kind: Kind,
    seed: Option<u64>,
    tick_hz: Option<u32>,
    ticks: Option<u64>,
    content: Option<String>,
    settings: BTreeMap<String, String>,
    inputs: Vec<RecordedInput>,
    pointers: Vec<RecordedPointer>,
    checkpoints: Vec<Checkpoint>,
    /// Expectations by line, ranges not yet resolved against the length.
    expects: Vec<(usize, RawExpect)>,
    /// Tick of the last input line.
    last_tick: Option<u64>,
    /// Set at the first input, check or expect line: no more headers after
    /// it.
    body: bool,
}

impl Parser {
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            seed: None,
            tick_hz: None,
            ticks: None,
            content: None,
            settings: BTreeMap::new(),
            inputs: Vec::new(),
            pointers: Vec::new(),
            checkpoints: Vec::new(),
            expects: Vec::new(),
            last_tick: None,
            body: false,
        }
    }

    pub(crate) fn parse(mut self, text: &str) -> Result<Parsed, SimError> {
        let kind = self.kind;
        let first = format!("keel-{} {VERSION}", kind.name());
        let mut versioned = false;
        let mut last_line = 0;
        for (index, line) in text.lines().enumerate() {
            let n = index + 1;
            last_line = n;
            let line = line.trim_start();
            if line.trim_end().is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |message: String| kind.error(n, message);
            if !versioned {
                versioned = true;
                let prefix = format!("keel-{} ", kind.name());
                match line.trim_end().strip_prefix(&prefix) {
                    Some(VERSION) => continue,
                    Some(other) => {
                        return Err(fail(format!(
                            "{} format version {other:?} is not supported \
                             (this build reads {VERSION})",
                            kind.name()
                        )));
                    }
                    None => {
                        return Err(fail(format!(
                            "not a Keel {}: the first line must be \"{first}\"",
                            kind.name()
                        )));
                    }
                }
            }
            if line.starts_with(|c: char| c.is_ascii_digit()) {
                self.input_line(line).map_err(&fail)?;
            } else {
                match line.split_whitespace().next() {
                    Some("check") => self.check_line(line).map_err(&fail)?,
                    Some("expect") if kind == Kind::Scenario => {
                        self.expect_line(n, line).map_err(&fail)?;
                    }
                    _ => self.header_line(line).map_err(fail)?,
                }
            }
        }
        if !versioned {
            return Err(kind.error(1, format!("empty {}: expected \"{first}\"", kind.name())));
        }
        if kind == Kind::Replay {
            self.required()
                .map_err(|message| kind.error(last_line, message))?;
        }
        let ticks = self.ticks.unwrap_or_else(|| {
            let inputs = self.last_tick.map(|tick| tick + 1);
            let checks = self.checkpoints.last().map(|c| c.tick);
            let expects = self.expects.iter().map(|(_, e)| e.last_tick()).max();
            inputs.max(checks).max(expects).unwrap_or(0)
        });
        let expects = std::mem::take(&mut self.expects)
            .into_iter()
            .map(|(line, raw)| {
                raw.resolve(line, ticks)
                    .map_err(|message| kind.error(line, message))
            })
            .collect::<Result<_, _>>()?;
        Ok(Parsed {
            seed: self.seed,
            tick_hz: self.tick_hz,
            ticks,
            content: self.content,
            settings: self.settings,
            inputs: self.inputs,
            pointers: self.pointers,
            checkpoints: self.checkpoints,
            expects,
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

    /// Marks the start of the body; a replay must have its headers by then.
    fn start_body(&mut self) -> Result<(), String> {
        if !self.body {
            if self.kind == Kind::Replay {
                self.required()?;
            }
            self.body = true;
        }
        Ok(())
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
                let (expect, keywords): (_, &[&str]) = match self.kind {
                    Kind::Replay => ("", &KEYWORDS[..6]),
                    Kind::Scenario => (" expect,", KEYWORDS),
                };
                let hint =
                    crate::diag::did_you_mean(crate::diag::suggest(key, keywords.iter().copied()));
                return Err(format!(
                    "unknown line {other:?}{hint} (expected seed, tick_hz, ticks, content, \
                     setting, check,{expect} or an input line such as \"60 +jump -left\" \
                     or \"60 +pointer@240,135\")"
                ));
            }
        }
        Ok(())
    }

    /// The length if it is known already: always in a replay, only with a
    /// `ticks` line in a scenario.
    fn after_end(&self, what: &str, tick: u64, reach: bool) -> Result<(), String> {
        let Some(ticks) = self.ticks else {
            return Ok(());
        };
        let past = if reach { tick > ticks } else { tick >= ticks };
        if past {
            let (verb, name) = (if reach { "reached" } else { "applied" }, self.kind.name());
            let hint = if self.kind == Kind::Scenario && !reach && tick < u64::MAX {
                format!("; if intentional, increase ticks to at least {}", tick + 1)
            } else {
                String::new()
            };
            return Err(format!(
                "{what} at tick {tick} is never {verb}: the {name} ends after {ticks} ticks{hint}"
            ));
        }
        Ok(())
    }

    fn check_line(&mut self, line: &str) -> Result<(), String> {
        self.start_body()?;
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
        self.after_end("checkpoint", tick, true)?;
        self.checkpoints.push(Checkpoint { tick, hash });
        Ok(())
    }

    fn expect_line(&mut self, n: usize, line: &str) -> Result<(), String> {
        self.start_body()?;
        let rest = line.trim_end().strip_prefix("expect").unwrap_or_default();
        let raw = RawExpect::parse(rest.trim_start())?;
        self.after_end("expectation", raw.last_tick(), true)?;
        self.expects.push((n, raw));
        Ok(())
    }

    fn input_line(&mut self, line: &str) -> Result<(), String> {
        self.start_body()?;
        let mut parts = line.split_whitespace();
        let tick: u64 = number(parts.next().unwrap_or_default(), "input tick")?;
        if let Some(last) = self.last_tick.filter(|&last| tick < last) {
            return Err(format!(
                "tick {tick} comes after tick {last}; input lines must be in tick order"
            ));
        }
        self.after_end("input", tick, false)?;
        let before = self.inputs.len() + self.pointers.len();
        for part in parts {
            let (edge, rest) = match part.chars().next() {
                Some('+') => (Some(Edge::Press), &part[1..]),
                Some('-') => (Some(Edge::Release), &part[1..]),
                _ => (None, part),
            };
            let (name, at) = match rest.split_once('@') {
                Some((name, at)) => (name, Some(at)),
                None => (rest, None),
            };
            if let Some(number) = pointer_number(name) {
                let event = pointer_event(tick, part, edge, at)?;
                let pointer = u8::try_from(number)
                    .ok()
                    .filter(|&n| usize::from(n) < MAX_POINTERS)
                    .ok_or_else(|| {
                        format!(
                            "{part:?} at tick {tick}: there are {MAX_POINTERS} pointers, \
                             pointer and pointer1 to pointer{}",
                            MAX_POINTERS - 1
                        )
                    })?;
                self.pointers.push(RecordedPointer {
                    tick,
                    pointer,
                    event,
                });
                continue;
            }
            let Some(edge) = edge else {
                return Err(format!(
                    "expected +action, -action or a pointer (+pointer@X,Y, pointer@X,Y, \
                     -pointer) at tick {tick}, got {part:?}"
                ));
            };
            if at.is_some() {
                return Err(format!(
                    "{part:?} at tick {tick}: only pointers have a position (+pointer@X,Y)"
                ));
            }
            if name.is_empty() {
                return Err(format!("missing action name after {part:?} at tick {tick}"));
            }
            self.inputs.push(RecordedInput {
                tick,
                action: name.into(),
                edge,
            });
        }
        if self.inputs.len() + self.pointers.len() == before {
            return Err(format!(
                "tick {tick} has no inputs (expected e.g. \"{tick} +jump\")"
            ));
        }
        self.last_tick = Some(tick);
        Ok(())
    }
}

/// A pointer token: `+pointer@X,Y`, `pointer@X,Y` or `-pointer`.
fn pointer_event(
    tick: u64,
    part: &str,
    edge: Option<Edge>,
    at: Option<&str>,
) -> Result<PointerEvent, String> {
    let position = |at: &str| {
        let parsed = at.split_once(',').and_then(|(x, y)| {
            let (x, y) = (x.parse::<f32>().ok()?, y.parse::<f32>().ok()?);
            (x.is_finite() && y.is_finite()).then_some([x, y])
        });
        parsed.ok_or_else(|| {
            format!("{part:?} at tick {tick}: expected a position X,Y such as 240,135.5")
        })
    };
    match (edge, at) {
        (Some(Edge::Press), Some(at)) => Ok(PointerEvent::Down(position(at)?)),
        (None, Some(at)) => Ok(PointerEvent::Move(position(at)?)),
        (Some(Edge::Release), None) => Ok(PointerEvent::Up),
        (Some(Edge::Press), None) => Err(format!(
            "{part:?} at tick {tick}: a pointer goes down at a position: {part}@X,Y"
        )),
        (None, None) => Err(format!(
            "{part:?} at tick {tick}: a pointer moves to a position: {part}@X,Y, \
             or goes down (+) or up (-)"
        )),
        (Some(Edge::Release), Some(_)) => Err(format!(
            "{part:?} at tick {tick}: a pointer goes up where it is; move it first \
             (pointer@X,Y -pointer)"
        )),
    }
}

/// The line (from 1) of replay or scenario `text` that `err` is about: the
/// line it carries, or else the first line that uses the unknown action,
/// sets the undeclared or invalid setting or names the content revision.
/// `None` if no line is to blame.
pub fn locate(text: &str, err: &SimError) -> Option<usize> {
    if let Some(line) = err.line() {
        return Some(line);
    }
    let find = |matches: &dyn Fn(&[&str]) -> bool| {
        text.lines().enumerate().find_map(|(i, line)| {
            let words: Vec<&str> = line.split_whitespace().collect();
            (!line.trim_start().starts_with('#') && matches(&words)).then_some(i + 1)
        })
    };
    match err {
        SimError::UnknownAction { name, .. } => find(&|words| {
            words
                .first()
                .is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()))
                && words[1..].iter().any(|w| w.get(1..) == Some(name.as_str()))
        }),
        SimError::UndeclaredSetting { name, .. } | SimError::BadSetting { name, .. } => {
            find(&|words| words.len() >= 2 && words[0] == "setting" && words[1] == name)
        }
        SimError::ContentMismatch { .. } => find(&|words| words.first() == Some(&"content")),
        _ => None,
    }
}

pub(crate) fn number<T: FromStr>(s: &str, what: &str) -> Result<T, String> {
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
            "line 5: expected +action, -action or a pointer (+pointer@X,Y, pointer@X,Y, \
             -pointer) at tick 1, got \"jump\""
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
    fn pointers_round_trip_through_text() {
        let replay = Replay::new(SimConfig::new(1), 100)
            .press(5, "fire")
            .pointer(5, 0, PointerEvent::Down([240.0, 135.5]))
            .pointer(6, 0, PointerEvent::Move([-3.25, 0.1]))
            .pointer(6, 2, PointerEvent::Down([1.0, 2.0]))
            .pointer(9, 0, PointerEvent::Up)
            .pointer(9, 2, PointerEvent::Up);
        let text = replay.to_string();
        assert_eq!(
            text,
            "keel-replay 1\nseed 1\ntick_hz 60\nticks 100\n\
             5 +fire +pointer@240,135.5\n6 pointer@-3.25,0.1 +pointer2@1,2\n\
             9 -pointer -pointer2\n"
        );
        assert_eq!(text.parse::<Replay>().unwrap(), replay);
        // Pointers alone make an input line, and `pointer0` is `pointer`.
        let tap: Replay = "keel-replay 1\nseed 0\ntick_hz 60\nticks 3\n2 +pointer0@1,1 -pointer\n"
            .parse()
            .unwrap();
        assert_eq!(
            tap.pointers,
            [
                RecordedPointer {
                    tick: 2,
                    pointer: 0,
                    event: PointerEvent::Down([1.0, 1.0])
                },
                RecordedPointer {
                    tick: 2,
                    pointer: 0,
                    event: PointerEvent::Up
                },
            ]
        );
    }

    #[test]
    fn bad_pointer_tokens_say_what_is_expected() {
        let head = "keel-replay 1\nseed 1\ntick_hz 60\nticks 10\n";
        let cases = [
            (
                "1 +pointer",
                "line 5: \"+pointer\" at tick 1: a pointer goes down at a position: +pointer@X,Y",
            ),
            (
                "1 pointer",
                "line 5: \"pointer\" at tick 1: a pointer moves to a position: pointer@X,Y, or goes down (+) or up (-)",
            ),
            (
                "1 -pointer@3,4",
                "line 5: \"-pointer@3,4\" at tick 1: a pointer goes up where it is; move it first (pointer@X,Y -pointer)",
            ),
            (
                "1 +pointer@3",
                "line 5: \"+pointer@3\" at tick 1: expected a position X,Y such as 240,135.5",
            ),
            (
                "1 +pointer@3,NaN",
                "line 5: \"+pointer@3,NaN\" at tick 1: expected a position X,Y such as 240,135.5",
            ),
            (
                "1 +pointer4@3,4",
                "line 5: \"+pointer4@3,4\" at tick 1: there are 4 pointers, pointer and pointer1 to pointer3",
            ),
            (
                "1 +fire@3,4",
                "line 5: \"+fire@3,4\" at tick 1: only pointers have a position (+pointer@X,Y)",
            ),
            (
                "10 -pointer",
                "line 5: input at tick 10 is never applied: the replay ends after 10 ticks",
            ),
        ];
        for (line, message) in cases {
            assert_eq!(bad(&format!("{head}{line}\n")), message, "{line}");
        }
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
