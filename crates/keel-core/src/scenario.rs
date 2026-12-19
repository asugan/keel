//! Scenarios: input at given ticks and expectations on state fields, as
//! plain text that agents write by hand and run as tests.
//!
//! ```text
//! keel-scenario 1
//! # Walk right for a second, then stop.
//! setting SPEED 120
//! 0 +right
//! 60 -right
//! expect 60 x > 100
//! expect 60..=end x = 120 within 2
//! expect 0..end y >= 0
//! expect end jump.len = 0
//! ```
//!
//! The lines are those of a [replay](crate::replay), except that:
//!
//! - the first line is `keel-scenario 1`;
//! - `seed`, `tick_hz` and `ticks` are optional. Without them the seed and
//!   tick rate come from the runner (seed 0 and 60 Hz for
//!   [`Scenario::run`], `--seed` and the game's rate on the command line)
//!   and the scenario lasts until the last tick a line names;
//! - `expect TICKS FIELD OP VALUE [within TOLERANCE]` lines check a state
//!   field.
//!
//! An expectation reads the field after `TICKS` ticks, before that tick's
//! input (like a checkpoint). `TICKS` is a tick, `end` (the last), or a range
//! checked at every tick in it: `A..B` (without `B`) or `A..=B`, where `B`
//! may be `end`. `FIELD` is a registered field name such as `player.hp`
//! (see [`crate::state`]), or `@sound.NAME`, how often the simulation has
//! played sound `NAME` so far ([`Session::played`]). `OP` is `=`, `!=`, `<`, `<=`, `>` or `>=`.
//! `VALUE` is a number, `true`, `false` or a string in double quotes (`\"`,
//! `\\`, `\n`, `\r` and `\t` escaped). Numbers are read at the field's
//! precision, so `x = 0.1` holds for an `f32` field set to `0.1`; `within`
//! allows an absolute difference for `=` and `!=`.
//!
//! A run reports each expectation that does not hold with its line, the
//! first tick it failed at and the value there.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Bound, RangeBounds};
use std::str::FromStr;

use crate::replay::{Kind, Parser, number, write_body, write_content};
use crate::{
    Checkpoint, Edge, PointerEvent, RecordedInput, RecordedPointer, Replay, Session, SimConfig,
    SimError, Simulation,
};
use crate::{State, Value};

const VERSION: &str = "1";

/// `@sound.NAME` is how often the simulation has played sound `NAME`
/// (see [`Session::played`]).
const SOUND_FIELD: &str = "@sound.";

/// A run to check: settings, input by tick and expectations on the state.
/// Seed and tick rate are optional; without them the runner's apply.
///
/// Read one from text ([`FromStr`], see the [module docs](self)) or build
/// it in code, then [`Scenario::run`] it:
///
/// ```
/// use keel_core::{Inspector, Scenario, Setup, Simulation, Tick};
///
/// #[derive(Debug)]
/// struct Walker { x: f32 }
///
/// impl Simulation for Walker {
///     const ACTIONS: &'static [&'static str] = &["left", "right"];
///     fn new(_: &mut Setup<'_>) -> Self { Walker { x: 0.0 } }
///     fn step(&mut self, tick: &mut Tick<'_>) {
///         self.x += tick.input.axis("left", "right");
///     }
///     fn inspect(&self, s: &mut Inspector<'_>) { s.field("x", self.x); }
/// }
///
/// let scenario: Scenario = "keel-scenario 1\n0 +right\n30 -right\nexpect 30..=end x = 30\n"
///     .parse()
///     .unwrap();
/// // An input at tick 30 needs tick 30 to run: 31 ticks.
/// assert_eq!(scenario.ticks, 31);
/// scenario.run::<Walker>().unwrap();
///
/// let err = Scenario::new(60)
///     .press(0, "right")
///     .release(20, "right")
///     .expect(60, "x >= 30")
///     .run::<Walker>()
///     .unwrap_err();
/// assert_eq!(err.to_string(), "expected x >= 30 at tick 60, got 20");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    pub seed: Option<u64>,
    pub tick_hz: Option<u32>,
    /// The content revision the scenario was written for; a run with
    /// another one is refused. `None` runs with any.
    pub content: Option<String>,
    /// Settings, applied over the runner's.
    pub settings: BTreeMap<String, String>,
    /// Ticks to run.
    pub ticks: u64,
    /// In the order applied: by tick, then as written within a tick.
    pub inputs: Vec<RecordedInput>,
    /// Pointer input, in the order applied (see [`Replay::pointers`]).
    pub pointers: Vec<RecordedPointer>,
    /// State hashes to reproduce, as in a [`Replay`].
    pub checkpoints: Vec<Checkpoint>,
    pub expects: Vec<Expect>,
}

impl Scenario {
    /// A scenario of `ticks` ticks with nothing in it yet.
    pub fn new(ticks: u64) -> Self {
        Self {
            seed: None,
            tick_hz: None,
            content: None,
            settings: BTreeMap::new(),
            ticks,
            inputs: Vec::new(),
            pointers: Vec::new(),
            checkpoints: Vec::new(),
            expects: Vec::new(),
        }
    }

    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    pub fn with_tick_hz(mut self, tick_hz: u32) -> Self {
        self.tick_hz = Some(tick_hz);
        self
    }

    pub fn with_setting(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.settings.insert(name.into(), value.into());
        self
    }

    /// Adds a press of `action` at `tick`.
    pub fn press(self, tick: u64, action: impl Into<String>) -> Self {
        self.input(tick, action.into(), Edge::Press)
    }

    /// Adds a release of `action` at `tick`.
    pub fn release(self, tick: u64, action: impl Into<String>) -> Self {
        self.input(tick, action.into(), Edge::Release)
    }

    /// Adds a press and a release of `action` at `tick`: pressed for that
    /// tick only.
    pub fn tap(self, tick: u64, action: impl Into<String>) -> Self {
        let action = action.into();
        self.input(tick, action.clone(), Edge::Press)
            .input(tick, action, Edge::Release)
    }

    /// Adds `event` for pointer `pointer` at `tick`.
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

    /// Adds a tap at `position` (pointer 0 down and up) at `tick`: a press
    /// that [`Input::pressed_in`](crate::Input::pressed_in) sees for that
    /// tick only.
    pub fn tap_at(self, tick: u64, position: [f32; 2]) -> Self {
        self.pointer(tick, 0, PointerEvent::Down(position))
            .pointer(tick, 0, PointerEvent::Up)
    }

    fn input(mut self, tick: u64, action: String, edge: Edge) -> Self {
        // Stable: inputs of one tick keep the order they were added in.
        let at = self.inputs.partition_point(|i| i.tick <= tick);
        self.inputs.insert(at, RecordedInput { tick, action, edge });
        self
    }

    /// Adds an expectation for the state after `tick` ticks, e.g.
    /// `expect(60, "player.hp = 3")` (the text after the ticks of an
    /// `expect` line). Panics if `condition` does not parse.
    pub fn expect(self, tick: u64, condition: &str) -> Self {
        self.expect_during(tick..=tick, condition)
    }

    /// Adds an expectation checked at every tick of `ticks`, e.g.
    /// `expect_during(0.., "player.y >= 0")`; an open end is the last tick.
    /// Panics if `condition` does not parse or the range is empty.
    pub fn expect_during(mut self, ticks: impl RangeBounds<u64>, condition: &str) -> Self {
        let condition = condition
            .parse()
            .unwrap_or_else(|err| panic!("invalid expectation {condition:?}: {err}"));
        let from = match ticks.start_bound() {
            Bound::Included(&t) => t,
            Bound::Excluded(&t) => t + 1,
            Bound::Unbounded => 0,
        };
        let to = match ticks.end_bound() {
            Bound::Included(&t) => Some(t),
            Bound::Excluded(&t) => t.checked_sub(1),
            Bound::Unbounded => Some(self.ticks),
        };
        let to = to
            .filter(|&to| to >= from)
            .unwrap_or_else(|| panic!("empty tick range for expectation {condition}"));
        self.expects.push(Expect {
            line: 0,
            from,
            to,
            condition,
        });
        self
    }

    /// The simulation config of a run: the scenario's seed, tick rate and
    /// settings over `defaults`, with the content revision of `defaults`.
    /// Fails if the scenario names another content revision.
    pub fn config(&self, defaults: &SimConfig) -> Result<SimConfig, SimError> {
        if let Some(content) = &self.content
            && defaults.content() != Some(content.as_str())
        {
            return Err(SimError::ContentMismatch {
                recorded: Some(content.clone()),
                current: defaults.content().map(String::from),
                scenario: true,
            });
        }
        let mut config = SimConfig::new(self.seed.unwrap_or(defaults.seed))
            .with_tick_hz(self.tick_hz.unwrap_or(defaults.tick_hz));
        if let Some(content) = defaults.content() {
            config = config.with_content(content);
        }
        for (name, value) in defaults.settings() {
            if !self.settings.contains_key(name) {
                config = config.with_setting(name, value);
            }
        }
        for (name, value) in &self.settings {
            config = config.with_setting(name.clone(), value.clone());
        }
        Ok(config)
    }

    /// A session with the scenario's input scheduled and expectations
    /// checked at tick 0. Step it and call [`Expectations::check`] after
    /// each tick until [`Scenario::ticks`], or use [`Scenario::run`].
    pub fn start<S: Simulation>(
        &self,
        defaults: &SimConfig,
    ) -> Result<(Session<S>, Expectations), SimError> {
        if let Some(e) = self.expects.iter().find(|e| e.to > self.ticks) {
            return Err(SimError::BadScenario {
                line: e.line,
                message: format!(
                    "expectation at tick {} is never checked: the scenario ends after {} ticks",
                    e.to, self.ticks
                ),
            });
        }
        let replay = Replay {
            config: self.config(defaults)?,
            ticks: self.ticks,
            inputs: self.inputs.clone(),
            pointers: self.pointers.clone(),
            checkpoints: self.checkpoints.clone(),
        };
        let session = Session::from_replay(&replay)?;
        let mut expectations = Expectations::new(self.expects.clone());
        expectations.check(&session)?;
        Ok((session, expectations))
    }

    /// Runs the scenario to its end with seed 0 and 60 ticks per second
    /// unless it sets them. Fails at the end with the first expectation
    /// that did not hold ([`SimError::ExpectFailed`]), else the first
    /// checkpoint that did not match ([`SimError::Diverged`]).
    pub fn run<S: Simulation>(&self) -> Result<Session<S>, SimError> {
        let (mut session, mut expectations) = self.start::<S>(&SimConfig::new(0))?;
        while session.tick() < self.ticks {
            session.step();
            expectations.check(&session)?;
        }
        expectations.result()?;
        match session.divergence() {
            Some(divergence) => Err(SimError::Diverged(divergence.clone())),
            None => Ok(session),
        }
    }
}

impl fmt::Display for Scenario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "keel-scenario {VERSION}")?;
        if let Some(seed) = self.seed {
            writeln!(f, "seed {seed}")?;
        }
        if let Some(hz) = self.tick_hz {
            writeln!(f, "tick_hz {hz}")?;
        }
        let settings = self.settings.iter().map(|(k, v)| (k.as_str(), v.as_str()));
        write_content(f, self.content.as_deref(), settings)?;
        writeln!(f, "ticks {}", self.ticks)?;
        write_body(f, &self.inputs, &self.pointers, &self.checkpoints)?;
        for e in &self.expects {
            writeln!(f, "expect {} {}", Ticks(e.from, e.to), e.condition)?;
        }
        Ok(())
    }
}

impl FromStr for Scenario {
    type Err = SimError;

    fn from_str(text: &str) -> Result<Self, SimError> {
        let parsed = Parser::new(Kind::Scenario).parse(text)?;
        Ok(Self {
            seed: parsed.seed,
            tick_hz: parsed.tick_hz,
            content: parsed.content,
            settings: parsed.settings,
            ticks: parsed.ticks,
            inputs: parsed.inputs,
            pointers: parsed.pointers,
            checkpoints: parsed.checkpoints,
            expects: parsed.expects,
        })
    }
}

/// `T` or `A..=B`.
struct Ticks(u64, u64);

impl fmt::Display for Ticks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == self.1 {
            write!(f, "{}", self.0)
        } else {
            write!(f, "{}..={}", self.0, self.1)
        }
    }
}

/// One expectation: `condition` holds after each of ticks `from..=to`.
#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    /// Its line in the scenario text, 0 if it was added in code.
    pub line: usize,
    pub from: u64,
    pub to: u64,
    pub condition: Condition,
}

/// `FIELD OP VALUE [within TOLERANCE]`, e.g. `player.hp >= 1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub field: String,
    pub op: Op,
    pub value: Literal,
    /// Absolute difference allowed by `=` and `!=` on numbers.
    pub within: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn holds(self, ord: Ordering) -> bool {
        match self {
            Self::Eq => ord == Ordering::Equal,
            Self::Ne => ord != Ordering::Equal,
            Self::Lt => ord == Ordering::Less,
            Self::Le => ord != Ordering::Greater,
            Self::Gt => ord == Ordering::Greater,
            Self::Ge => ord != Ordering::Less,
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Eq => "=",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        })
    }
}

/// The value an expectation compares with.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Bool(bool),
    /// As written, so it can be read at the precision of the field.
    Number(String),
    Str(String),
}

impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(v) => write!(f, "{v}"),
            Self::Number(v) => f.write_str(v),
            Self::Str(v) => {
                f.write_str("\"")?;
                for c in v.chars() {
                    match c {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\r' => f.write_str("\\r")?,
                        '\t' => f.write_str("\\t")?,
                        c => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
        }
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.field, self.op, self.value)?;
        match self.within {
            Some(tolerance) => write!(f, " within {tolerance}"),
            None => Ok(()),
        }
    }
}

impl FromStr for Condition {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        const FORM: &str = "expected FIELD OP VALUE, e.g. \"player.hp >= 1\" \
                            (OP: = != < <= > >=, with spaces around it)";
        let text = text.trim();
        let (field, rest) = text.split_once(char::is_whitespace).ok_or(FORM)?;
        let rest = rest.trim_start();
        let (op, rest) = rest.split_once(char::is_whitespace).ok_or(FORM)?;
        let op = match op {
            "=" | "==" => Op::Eq,
            "!=" => Op::Ne,
            "<" => Op::Lt,
            "<=" => Op::Le,
            ">" => Op::Gt,
            ">=" => Op::Ge,
            other => return Err(format!("unknown operator {other:?}; {FORM}")),
        };
        let rest = rest.trim_start();
        let (value, rest) = if let Some(quoted) = rest.strip_prefix('"') {
            let (value, rest) = unquote(quoted)?;
            (Literal::Str(value), rest)
        } else {
            let (word, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let value = match word {
                "" => return Err(FORM.into()),
                "true" => Literal::Bool(true),
                "false" => Literal::Bool(false),
                n if n.parse::<f64>().is_ok() => Literal::Number(n.into()),
                other => {
                    return Err(format!(
                        "expected a number, true, false or a \"quoted string\", got {other:?}"
                    ));
                }
            };
            (value, rest)
        };
        let within = match rest.split_whitespace().collect::<Vec<_>>()[..] {
            [] => None,
            ["within", tolerance] => {
                let t: f64 = tolerance
                    .parse()
                    .ok()
                    .filter(|t: &f64| *t >= 0.0 && t.is_finite())
                    .ok_or_else(|| {
                        format!("within: expected a non-negative number, got {tolerance:?}")
                    })?;
                if !matches!(value, Literal::Number(_)) || !matches!(op, Op::Eq | Op::Ne) {
                    return Err("within only applies to = and != with a number".into());
                }
                Some(t)
            }
            _ => {
                return Err(format!(
                    "unexpected {:?} after the value (only \"within TOLERANCE\" may follow)",
                    rest.trim()
                ));
            }
        };
        Ok(Self {
            field: field.into(),
            op,
            value,
            within,
        })
    }
}

/// Reads a string after its opening quote; returns it and the rest.
fn unquote(s: &str) -> Result<(String, &str), String> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &s[i + 1..])),
            '\\' => match chars.next().map(|(_, c)| c) {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                other => {
                    let got = other.map_or("end of line".into(), |c| format!("\\{c}"));
                    return Err(format!(
                        "bad escape {got} in a string (escapes: \\\" \\\\ \\n \\r \\t)"
                    ));
                }
            },
            c => out.push(c),
        }
    }
    Err("string without a closing quote".into())
}

impl Condition {
    /// Whether the condition holds for `actual`. Fails if they cannot be
    /// compared (a number with a string, an order on true/false, …).
    pub fn holds(&self, actual: &Value) -> Result<bool, String> {
        let mismatch = || {
            let kind = match actual {
                Value::Bool(_) => "true/false",
                Value::Str(_) => "a string",
                _ => "a number",
            };
            Err(format!(
                "{} is {kind} ({actual}); it cannot be compared with {}",
                self.field, self.value
            ))
        };
        let ord = match (&self.value, actual) {
            (Literal::Bool(b), Value::Bool(a)) => a.cmp(b),
            (Literal::Str(b), Value::Str(a)) => a.as_str().cmp(b),
            (Literal::Number(text), _) => {
                let Some(ord) = self.compare_number(text, actual) else {
                    return mismatch();
                };
                ord
            }
            _ => return mismatch(),
        };
        if !matches!(self.op, Op::Eq | Op::Ne) && !matches!(self.value, Literal::Number(_)) {
            return Err(format!(
                "{} {} {}: only = and != compare true/false and strings",
                self.field, self.op, self.value
            ));
        }
        Ok(self.op.holds(ord))
    }

    /// `actual` against the number `text`, read at `actual`'s precision;
    /// `None` if `actual` is not a number. NaN only equals NaN; with
    /// `within`, a difference up to the tolerance counts as equal.
    fn compare_number(&self, text: &str, actual: &Value) -> Option<Ordering> {
        let exact = |a: i128| text.parse::<i128>().ok().map(|b| a.cmp(&b));
        let (a, b) = match *actual {
            Value::Int(a) => match exact(i128::from(a)) {
                Some(ord) if self.within.is_none() => return Some(ord),
                _ => (a as f64, text.parse::<f64>().ok()?),
            },
            Value::UInt(a) => match exact(i128::from(a)) {
                Some(ord) if self.within.is_none() => return Some(ord),
                _ => (a as f64, text.parse::<f64>().ok()?),
            },
            Value::F32(a) => (f64::from(a), f64::from(text.parse::<f32>().ok()?)),
            Value::F64(a) => (a, text.parse::<f64>().ok()?),
            Value::Bool(_) | Value::Str(_) => return None,
        };
        if let Some(tolerance) = self.within
            && (a - b).abs() <= tolerance
        {
            return Some(Ordering::Equal);
        }
        Some(match a.partial_cmp(&b) {
            Some(ord) => ord,
            None if a.is_nan() && b.is_nan() => Ordering::Equal,
            // NaN on one side: unequal, and neither less nor greater holds
            // for both orders, so call it greater for `<`, less for `>`.
            None => match self.op {
                Op::Lt | Op::Le => Ordering::Greater,
                _ => Ordering::Less,
            },
        })
    }
}

/// An `expect` line before its ticks are resolved against the length.
pub(crate) struct RawExpect {
    spec: String,
    from: u64,
    /// `None` for `end`.
    to: Option<u64>,
    /// `A..B`: `B` itself is not checked.
    exclusive: bool,
    condition: Condition,
}

impl RawExpect {
    /// Reads `TICKS CONDITION`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let (spec, condition) = text
            .split_once(char::is_whitespace)
            .ok_or("expected \"expect TICKS FIELD OP VALUE\", e.g. \"expect 60 player.hp = 3\"")?;
        let bad =
            || format!("expected a tick, a range such as 0..=60 or 0..end, or end; got {spec:?}");
        let at = |s: &str| match s {
            "end" => Ok(None),
            s if s.starts_with(|c: char| c.is_ascii_digit()) => {
                number(s, "expect tick").map(Some).map_err(|_| bad())
            }
            _ => Err(bad()),
        };
        let (from, to, exclusive) = match spec.split_once("..") {
            Some((from, to)) => {
                let (to, exclusive) = match to.strip_prefix('=') {
                    Some(to) => (to, false),
                    None => (to, true),
                };
                let from = at(from)?.ok_or_else(bad)?;
                (from, at(to)?, exclusive)
            }
            None => match at(spec)? {
                Some(tick) => (tick, Some(tick), false),
                None => (u64::MAX, None, false),
            },
        };
        let condition = condition.parse()?;
        Ok(Self {
            spec: spec.into(),
            from,
            to,
            exclusive,
            condition,
        })
    }

    /// The last tick named, 0 for `end`; sets the default length.
    pub(crate) fn last_tick(&self) -> u64 {
        match self.to {
            Some(to) => to,
            None if self.from == u64::MAX => 0,
            None => self.from,
        }
    }

    pub(crate) fn resolve(self, line: usize, ticks: u64) -> Result<Expect, String> {
        let from = if self.from == u64::MAX && self.to.is_none() {
            ticks
        } else {
            self.from
        };
        let to = self.to.unwrap_or(ticks);
        let to = if self.exclusive {
            to.checked_sub(1)
        } else {
            Some(to)
        };
        let to = to
            .filter(|&to| to >= from)
            .ok_or_else(|| format!("tick range {} is empty", self.spec))?;
        if to > ticks {
            return Err(format!(
                "expectation at tick {to} is never checked: the scenario ends after {ticks} ticks"
            ));
        }
        Ok(Expect {
            line,
            from,
            to,
            condition: self.condition,
        })
    }
}

/// An expectation that did not hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    /// Line in the scenario text, 0 if added in code.
    pub line: usize,
    /// The first tick it did not hold at.
    pub tick: u64,
    /// The ticks it was meant to hold at.
    pub from: u64,
    pub to: u64,
    pub condition: Condition,
    /// The field's value at `tick`.
    pub actual: Value,
}

/// `line 7: expected x > 100 at tick 60, got 87.5`, or for a range
/// `line 8: expected y >= 0 at ticks 0..=120, got -1 at tick 37 (held at
/// 0..=36)`.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: ", self.line)?;
        }
        self.write_detail(f)
    }
}

impl Failure {
    /// The message without the `line N: ` prefix.
    pub fn detail(&self) -> String {
        struct Detail<'a>(&'a Failure);
        impl fmt::Display for Detail<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.write_detail(f)
            }
        }
        Detail(self).to_string()
    }

    fn write_detail(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.from == self.to {
            return write!(
                f,
                "expected {} at tick {}, got {}",
                self.condition, self.tick, self.actual
            );
        }
        write!(
            f,
            "expected {} at ticks {}..={}, got {} at tick {}",
            self.condition, self.from, self.to, self.actual, self.tick
        )?;
        if self.tick > self.from {
            write!(f, " (held at {}..={})", self.from, self.tick - 1)?;
        }
        Ok(())
    }
}

/// The expectations of a scenario run, checked one tick boundary at a
/// time. Each one that fails is reported once, at the first tick it fails.
#[derive(Debug, Clone)]
pub struct Expectations {
    expects: Vec<Expect>,
    failed: Vec<bool>,
    failures: Vec<Failure>,
    /// The last tick checked.
    checked: Option<u64>,
}

impl Expectations {
    pub fn new(expects: Vec<Expect>) -> Self {
        Self {
            failed: vec![false; expects.len()],
            expects,
            failures: Vec::new(),
            checked: None,
        }
    }

    /// Checks the expectations for the session's current tick. Fails, with
    /// [`SimError::BadScenario`], on a field the simulation does not
    /// register or a value it cannot be compared with; an expectation that
    /// does not hold is a [`Failure`], not an error.
    pub fn check<S: Simulation>(&mut self, session: &Session<S>) -> Result<(), SimError> {
        let tick = session.tick();
        for (e, failed) in self.expects.iter().zip(&mut self.failed) {
            if *failed || tick < e.from || tick > e.to {
                continue;
            }
            let fail = |message: String| SimError::BadScenario {
                line: e.line,
                message,
            };
            let field = e.condition.field.as_str();
            let state;
            let played;
            let actual = if let Some(sound) = field.strip_prefix(SOUND_FIELD) {
                played = Value::from(
                    session
                        .played(sound)
                        .map_err(|err| fail(format!("{field}: {err}")))?,
                );
                &played
            } else {
                state = session
                    .fields(&[field])
                    .map_err(|err| fail(err.to_string()))?;
                value_of(&state, field).map_err(fail)?
            };
            if !e.condition.holds(actual).map_err(fail)? {
                *failed = true;
                self.failures.push(Failure {
                    line: e.line,
                    tick,
                    from: e.from,
                    to: e.to,
                    condition: e.condition.clone(),
                    actual: actual.clone(),
                });
            }
        }
        self.checked = Some(tick);
        Ok(())
    }

    /// The expectations that did not hold, by tick, then line.
    pub fn failures(&self) -> Vec<&Failure> {
        let mut failures: Vec<_> = self.failures.iter().collect();
        failures.sort_by_key(|f| (f.tick, f.line));
        failures
    }

    /// The first tick an expectation failed at.
    pub fn failed_at(&self) -> Option<u64> {
        self.failures.iter().map(|f| f.tick).min()
    }

    /// Expectations in the scenario.
    pub fn len(&self) -> usize {
        self.expects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.expects.is_empty()
    }

    /// Expectations checked at all their ticks without failing.
    pub fn passed(&self) -> usize {
        self.expects
            .iter()
            .zip(&self.failed)
            .filter(|(e, failed)| !**failed && self.checked.is_some_and(|c| c >= e.to))
            .count()
    }

    /// `Ok` once every expectation was checked and held; otherwise the
    /// earliest failure, or an expectation the run did not reach.
    pub fn result(&self) -> Result<(), SimError> {
        let failures = self.failures();
        if let Some(first) = failures.first() {
            let mut message = first.detail();
            if failures.len() > 1 {
                let more = failures.len() - 1;
                let s = if more == 1 { "" } else { "s" };
                message.push_str(&format!(" ({more} more failed expectation{s})"));
            }
            return Err(SimError::ExpectFailed {
                line: first.line,
                message,
            });
        }
        if let Some(e) = self
            .expects
            .iter()
            .find(|e| self.checked.is_none_or(|c| c < e.to))
        {
            let ran = self
                .checked
                .map_or("no ticks".into(), |c| format!("{c} ticks"));
            return Err(SimError::ExpectFailed {
                line: e.line,
                message: format!(
                    "expected {} at tick {}, but the run ended after {ran}",
                    e.condition, e.to
                ),
            });
        }
        Ok(())
    }
}

/// The value of `field` in a selection made with it as the pattern, which
/// is a group if no field has exactly that name.
fn value_of<'a>(state: &'a State, field: &str) -> Result<&'a Value, String> {
    state.get(field).ok_or_else(|| {
        let names: Vec<&str> = state.iter().map(|(n, _)| n).take(4).collect();
        let more = if state.len() > names.len() {
            ", …"
        } else {
            ""
        };
        format!(
            "{field:?} is a group, not a field; name one of its fields ({}{more})",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(text: &str) -> Condition {
        text.parse().unwrap()
    }

    fn holds(text: &str, actual: impl Into<Value>) -> bool {
        cond(text).holds(&actual.into()).unwrap()
    }

    #[test]
    fn compares_numbers_at_the_fields_precision() {
        assert!(holds("x = 0.1", 0.1f32));
        assert!(holds("x = 0.1", 0.1f64));
        assert!(!holds("x = 0.1", 0.100_000_1f64));
        assert!(holds("x = 0.1 within 0.001", 0.100_000_1f64));
        assert!(!holds("x != 2 within 0.5", 2.4f32));
        assert!(holds("n = 3", 3u32));
        assert!(holds("n > -1", 0u32));
        assert!(holds("n < 2.5", 2i64));
        assert!(holds("n = 9007199254740993", 9_007_199_254_740_993u64));
        assert!(!holds("n = 9007199254740992", 9_007_199_254_740_993u64));
        assert!(holds("n <= 3", -3i32));
        assert!(holds("n >= 3", 3i32));
        assert!(holds("x = 0", -0.0f32));
        assert!(holds("x = NaN", f32::NAN));
        assert!(!holds("x < 1", f32::NAN));
        assert!(!holds("x > 1", f32::NAN));
        assert!(holds("x != 1", f32::NAN));
    }

    #[test]
    fn compares_bools_and_strings_for_equality_only() {
        assert!(holds("alive = true", true));
        assert!(holds("alive != true", false));
        assert!(holds("name = \"sir \\\"k\\\"\"", "sir \"k\""));
        assert!(holds("name != \"a b\"", "a"));
        let err = cond("alive < true").holds(&Value::Bool(true)).unwrap_err();
        assert_eq!(
            err,
            "alive < true: only = and != compare true/false and strings"
        );
        let err = cond("hp = \"3\"").holds(&Value::UInt(3)).unwrap_err();
        assert_eq!(err, "hp is a number (3); it cannot be compared with \"3\"");
        let err = cond("name = 3").holds(&"x".into()).unwrap_err();
        assert_eq!(
            err,
            "name is a string (\"x\"); it cannot be compared with 3"
        );
    }

    #[test]
    fn conditions_read_back_as_written() {
        for text in [
            "x = 1.5",
            "x != 2 within 0.25",
            "player.hp >= 3",
            "name = \"a \\\"b\\\"\\n\"",
            "alive = false",
            "n < -7",
        ] {
            assert_eq!(cond(text).to_string(), text);
        }
        assert_eq!(cond("  x   ==   1  ").to_string(), "x = 1");
    }

    #[test]
    fn rejects_bad_conditions() {
        let bad = |text: &str| text.parse::<Condition>().unwrap_err();
        assert!(bad("x").starts_with("expected FIELD OP VALUE"));
        assert!(bad("x>1").starts_with("expected FIELD OP VALUE"));
        assert!(bad("x => 1").starts_with("unknown operator \"=>\""));
        assert_eq!(
            bad("x = one"),
            "expected a number, true, false or a \"quoted string\", got \"one\""
        );
        assert_eq!(bad("x = \"open"), "string without a closing quote");
        assert_eq!(
            bad("x = 1 within"),
            "unexpected \"within\" after the value (only \"within TOLERANCE\" may follow)"
        );
        assert_eq!(
            bad("x = 1 within -1"),
            "within: expected a non-negative number, got \"-1\""
        );
        assert_eq!(
            bad("x < 1 within 1"),
            "within only applies to = and != with a number"
        );
    }

    fn parse(text: &str) -> Result<Scenario, String> {
        text.parse::<Scenario>().map_err(|e| e.to_string())
    }

    #[test]
    fn reads_and_writes_scenarios() {
        let text = "keel-scenario 1\n# walk\nsetting SPEED 120\n0 +right\n60 -right\n\
                    expect 60 x > 100\nexpect 60..=end x = 120 within 2\n\
                    expect 0..end y >= 0\nexpect end jump.len = 0\n";
        let s = parse(text).unwrap();
        assert_eq!((s.seed, s.tick_hz, s.ticks), (None, None, 61));
        assert_eq!(s.settings.get("SPEED").map(String::as_str), Some("120"));
        let spans: Vec<_> = s.expects.iter().map(|e| (e.line, e.from, e.to)).collect();
        assert_eq!(spans, [(6, 60, 60), (7, 60, 61), (8, 0, 60), (9, 61, 61)]);
        let written = s.to_string();
        assert_eq!(
            written,
            "keel-scenario 1\nsetting SPEED 120\nticks 61\n0 +right\n60 -right\n\
             expect 60 x > 100\nexpect 60..=61 x = 120 within 2\nexpect 0..=60 y >= 0\n\
             expect 61 jump.len = 0\n"
        );
        let again = parse(&written).unwrap();
        assert_eq!(again.expects.len(), 4);
        assert_eq!(again.to_string(), written);

        let s = parse("keel-scenario 1\nseed 3\ntick_hz 30\nticks 90\nexpect end x = 1\n").unwrap();
        assert_eq!((s.seed, s.tick_hz, s.ticks), (Some(3), Some(30), 90));
        assert_eq!((s.expects[0].from, s.expects[0].to), (90, 90));
        assert_eq!(parse("keel-scenario 1\n").unwrap().ticks, 0);
        // The length defaults to cover the last expectation or check.
        assert_eq!(
            parse("keel-scenario 1\nexpect 0..=45 x = 1\n")
                .unwrap()
                .ticks,
            45
        );
        assert_eq!(
            parse("keel-scenario 1\nexpect 0..45 x = 1\n")
                .unwrap()
                .ticks,
            45
        );
    }

    #[test]
    fn reports_the_line_of_each_problem() {
        let bad = |text: &str| parse(text).unwrap_err();
        assert_eq!(
            bad("keel-replay 1\n"),
            "line 1: not a Keel scenario: the first line must be \"keel-scenario 1\""
        );
        assert_eq!(
            bad(""),
            "line 1: empty scenario: expected \"keel-scenario 1\""
        );
        let head = "keel-scenario 1\nticks 10\n";
        assert_eq!(
            bad(&format!("{head}expect 11 x = 1\n")),
            "line 3: expectation at tick 11 is never reached: the scenario ends after 10 ticks"
        );
        assert_eq!(
            bad(&format!("{head}10 +a\n")),
            "line 3: input at tick 10 is never applied: the scenario ends after 10 ticks; if intentional, increase ticks to at least 11"
        );
        assert_eq!(
            bad(&format!("{head}expect 5..5 x = 1\n")),
            "line 3: tick range 5..5 is empty"
        );
        assert_eq!(
            bad(&format!("{head}expect soon x = 1\n")),
            "line 3: expected a tick, a range such as 0..=60 or 0..end, or end; got \"soon\""
        );
        assert_eq!(
            bad(&format!("{head}expect 3\n")),
            "line 3: expected \"expect TICKS FIELD OP VALUE\", e.g. \"expect 60 player.hp = 3\""
        );
        assert!(bad(&format!("{head}expect 3 x ~ 1\n")).starts_with("line 3: unknown operator"));
        assert_eq!(
            bad(&format!("{head}expect 3 x = 1\nseed 1\n")),
            "line 4: header line \"seed 1\" after the inputs; headers go first"
        );
        assert!(
            bad(&format!("{head}wait 3\n"))
                .contains("expected seed, tick_hz, ticks, content, setting, check, expect,")
        );
        // Replays do not take expect lines.
        let err = "keel-replay 1\nseed 1\ntick_hz 60\nticks 9\nexpect 1 x = 1\n"
            .parse::<Replay>()
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("line 5: unknown line \"expect\""), "{err}");
    }

    #[test]
    fn config_layers_the_scenario_over_the_defaults() {
        let defaults = SimConfig::new(5)
            .with_tick_hz(30)
            .with_content("r1")
            .with_setting("A", "1")
            .with_setting("B", "2");
        let s = Scenario::new(1).with_setting("B", "3");
        let config = s.config(&defaults).unwrap();
        assert_eq!(
            (config.seed, config.tick_hz, config.content()),
            (5, 30, Some("r1"))
        );
        assert_eq!(
            config.settings().collect::<Vec<_>>(),
            [("A", "1"), ("B", "3")]
        );
        let config = s
            .clone()
            .with_seed(9)
            .with_tick_hz(60)
            .config(&defaults)
            .unwrap();
        assert_eq!((config.seed, config.tick_hz), (9, 60));
        let mut other = s.clone();
        other.content = Some("r2".into());
        assert_eq!(
            other.config(&defaults).unwrap_err().to_string(),
            "scenario is for content \"r2\" but content \"r1\" is loaded"
        );
        other.content = Some("r1".into());
        assert!(other.config(&defaults).is_ok());
    }

    #[test]
    fn builder_keeps_inputs_in_tick_order() {
        let s = Scenario::new(10)
            .press(5, "a")
            .tap(2, "b")
            .release(5, "c")
            .expect_during(3.., "x = 1")
            .expect_during(..4, "y = 1");
        let order: Vec<_> = s
            .inputs
            .iter()
            .map(|i| (i.tick, i.action.as_str()))
            .collect();
        assert_eq!(order, [(2, "b"), (2, "b"), (5, "a"), (5, "c")]);
        assert_eq!((s.expects[0].from, s.expects[0].to), (3, 10));
        assert_eq!((s.expects[1].from, s.expects[1].to), (0, 3));
    }

    #[test]
    fn failures_name_the_first_failing_tick() {
        let failure = Failure {
            line: 8,
            tick: 37,
            from: 0,
            to: 120,
            condition: cond("y >= 0"),
            actual: Value::F32(-1.0),
        };
        assert_eq!(
            failure.to_string(),
            "line 8: expected y >= 0 at ticks 0..=120, got -1 at tick 37 (held at 0..=36)"
        );
        let failure = Failure {
            line: 0,
            from: 60,
            to: 60,
            tick: 60,
            ..failure
        };
        assert_eq!(failure.to_string(), "expected y >= 0 at tick 60, got -1");
    }
}
