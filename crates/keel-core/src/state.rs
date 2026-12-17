//! Named state fields, state snapshots and checkpoints.
//!
//! A simulation lists the fields that make up its state in
//! [`Simulation::inspect`], in a fixed order:
//!
//! ```
//! use keel_core::{Inspector, Session, SimConfig, Simulation, Setup, Tick, Value};
//!
//! struct Game { x: f32, hp: u32, enemies: Vec<[f32; 2]> }
//!
//! impl Simulation for Game {
//!     fn new(_: &mut Setup<'_>) -> Self {
//!         Game { x: 0.0, hp: 3, enemies: vec![[10.0, 0.0], [20.0, 5.0]] }
//!     }
//!     fn step(&mut self, _: &mut Tick<'_>) { self.x += 0.5; }
//!     fn inspect(&self, s: &mut Inspector<'_>) {
//!         s.group("player", |s| {
//!             s.field("x", self.x);
//!             s.field("hp", self.hp);
//!         });
//!         s.list("enemy", &self.enemies, |s, e| {
//!             s.field("x", e[0]);
//!             s.field("y", e[1]);
//!         });
//!     }
//! }
//!
//! let mut session = Session::<Game>::new(SimConfig::new(0)).unwrap();
//! session.run(30);
//! let state = session.state();
//! assert_eq!(state.get("player.x"), Some(&Value::F32(15.0)));
//! assert_eq!(state.select(&["enemy.1"]).unwrap().to_string(), "enemy.1.x=20\nenemy.1.y=5\n");
//! ```
//!
//! The same fields give the [`Checkpoint`] hash, so two runs with equal
//! checkpoints have equal registered state. Fields left out are not
//! compared: register everything later ticks depend on.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use crate::{SimError, Simulation};

/// The value of a state field. Floats compare by their bits, except that
/// every NaN is equal (NaN bits differ between CPUs and WebAssembly).
#[derive(Debug, Clone)]
pub enum Value {
    Bool(bool),
    Int(i64),
    UInt(u64),
    F32(f32),
    F64(f64),
    Str(String),
}

impl Value {
    /// Numbers as `f64` (exact for `F32` and integers up to 2^53).
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Int(v) => Some(v as f64),
            Self::UInt(v) => Some(v as f64),
            Self::F32(v) => Some(f64::from(v)),
            Self::F64(v) => Some(v),
            Self::Bool(_) | Self::Str(_) => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match *self {
            Self::Bool(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(v) => Some(v),
            _ => None,
        }
    }
}

/// Float bits with every NaN made the same.
fn f32_bits(v: f32) -> u32 {
    if v.is_nan() {
        f32::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

fn f64_bits(v: f64) -> u64 {
    if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::UInt(a), Self::UInt(b)) => a == b,
            (Self::F32(a), Self::F32(b)) => f32_bits(*a) == f32_bits(*b),
            (Self::F64(a), Self::F64(b)) => f64_bits(*a) == f64_bits(*b),
            (Self::Str(a), Self::Str(b)) => a == b,
            _ => false,
        }
    }
}

/// Numbers as Rust prints them (shortest form that reads back exactly),
/// strings quoted.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(v) => write!(f, "{v}"),
            Self::Int(v) => write!(f, "{v}"),
            Self::UInt(v) => write!(f, "{v}"),
            Self::F32(v) => write!(f, "{v}"),
            Self::F64(v) => write!(f, "{v}"),
            Self::Str(v) => write!(f, "{v:?}"),
        }
    }
}

macro_rules! value_from {
    ($variant:ident($target:ty): $($t:ty),*) => {$(
        impl From<$t> for Value {
            fn from(v: $t) -> Self {
                Self::$variant(v as $target)
            }
        }
    )*};
}

value_from!(Int(i64): i8, i16, i32, i64, isize);
value_from!(UInt(u64): u8, u16, u32, u64, usize);

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Self::F32(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Self::F64(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::Str(v.into())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::Str(v)
    }
}

impl From<&String> for Value {
    fn from(v: &String) -> Self {
        Self::Str(v.clone())
    }
}

impl From<char> for Value {
    fn from(v: char) -> Self {
        Self::Str(v.into())
    }
}

/// What [`Simulation::inspect`] gets: registers named fields in order.
///
/// Names are dot-separated paths such as `player.hp`, without whitespace,
/// `=`, `,` or `*`, and without empty parts. An invalid name panics, as does
/// a name registered twice when a [`State`] is taken.
pub struct Inspector<'a> {
    sink: Sink<'a>,
    /// Names of the enclosing groups, each followed by a dot (not kept
    /// when hashing).
    prefix: String,
}

enum Sink<'a> {
    Hash(&'a mut StateHasher),
    Collect {
        fields: &'a mut Vec<(String, Value)>,
        /// Keep only fields matching one of these (see [`State::select`]).
        only: Option<&'a [&'a str]>,
    },
}

/// Hash stream markers, above any name length so they cannot be mistaken
/// for one.
const GROUP: u64 = u64::MAX - 1;
const ITEM: u64 = u64::MAX - 2;
const END: u64 = u64::MAX - 3;

impl<'a> Inspector<'a> {
    fn new(sink: Sink<'a>) -> Self {
        Self {
            sink,
            prefix: String::new(),
        }
    }

    /// Registers the field `name` (inside the current group, if any).
    #[inline]
    pub fn field(&mut self, name: &str, value: impl Into<Value>) {
        check_name(name);
        match &mut self.sink {
            Sink::Hash(hasher) => hasher.field(name, &value.into()),
            Sink::Collect { fields, only } => {
                let len = self.prefix.len();
                self.prefix.push_str(name);
                if only.is_none_or(|only| only.iter().any(|p| matches(&self.prefix, p))) {
                    fields.push((self.prefix.clone(), value.into()));
                }
                self.prefix.truncate(len);
            }
        }
    }

    /// Registers the fields `f` adds under `name.`, e.g. `player.x` for
    /// `group("player", |s| s.field("x", x))`.
    pub fn group(&mut self, name: &str, f: impl FnOnce(&mut Self)) {
        check_name(name);
        if let Sink::Hash(hasher) = &mut self.sink {
            hasher.word(GROUP);
            hasher.bytes(name.as_bytes());
            f(self);
            if let Sink::Hash(hasher) = &mut self.sink {
                hasher.word(END);
            }
            return;
        }
        let len = self.prefix.len();
        self.prefix.push_str(name);
        self.prefix.push('.');
        f(self);
        self.prefix.truncate(len);
    }

    /// Registers each item's fields under `name.INDEX.`, counting from 0,
    /// followed by `name.len`.
    pub fn list<I: IntoIterator>(
        &mut self,
        name: &str,
        items: I,
        mut f: impl FnMut(&mut Self, I::Item),
    ) {
        self.group(name, |s| {
            let mut count = 0u64;
            for item in items {
                if let Sink::Hash(hasher) = &mut s.sink {
                    hasher.word(ITEM);
                    hasher.word(count);
                    f(s, item);
                    if let Sink::Hash(hasher) = &mut s.sink {
                        hasher.word(END);
                    }
                } else {
                    let len = s.prefix.len();
                    let _ = write!(s.prefix, "{count}.");
                    f(s, item);
                    s.prefix.truncate(len);
                }
                count += 1;
            }
            s.field("len", count);
        });
    }
}

/// Whether field `name` is selected by `pattern`: the name itself, a group
/// it is in, or `*`.
fn matches(name: &str, pattern: &str) -> bool {
    pattern == "*"
        || name
            .strip_prefix(pattern)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

#[inline]
fn check_name(name: &str) {
    assert!(
        valid_name(name),
        "invalid state field name {name:?}: use dot-separated parts without \
         whitespace, '=', ',' or '*'"
    );
}

/// One pass over the bytes: this runs for every field of every checkpoint.
#[inline]
fn valid_name(name: &str) -> bool {
    let mut bad = name.is_empty() || name.ends_with('.');
    let mut prev = b'.';
    for &b in name.as_bytes() {
        bad |= matches!(b, b'\0'..=b' ' | b'=' | b',' | b'*') || (b == b'.' && prev == b'.');
        prev = b;
    }
    if !name.is_ascii() {
        bad |= name.chars().any(char::is_whitespace);
    }
    !bad
}

/// The checkpoint hash: FxHash-style word mixing (each step is a bijection
/// of the running hash, so one changed word always changes the result)
/// with a SplitMix64 finish, over the registration calls: each field's
/// name, type and value, with groups and list items as markers around
/// their fields (so `group("a", …x…)` and a field `"a.x"` hash
/// differently). Part of the replay format: changing it breaks recorded
/// checkpoints.
pub(crate) struct StateHasher(u64);

impl StateHasher {
    pub(crate) fn new() -> Self {
        Self(0x6b65_656c_7374_6174) // "keelstat"
    }

    #[inline]
    pub(crate) fn word(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    /// Length, then 8-byte little-endian chunks, the last zero-padded.
    pub(crate) fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        self.chunks(bytes);
    }

    /// 8-byte little-endian chunks, the last zero-padded.
    #[inline]
    fn chunks(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.word(u64::from_le_bytes(chunk));
        }
        if !rest.is_empty() {
            let mut last = 0u64;
            for (i, &b) in rest.iter().enumerate() {
                last |= u64::from(b) << (8 * i);
            }
            self.word(last);
        }
    }

    /// `name length << 8 | type`, the name's chunks, then the value.
    #[inline]
    fn field(&mut self, name: &str, value: &Value) {
        let (tag, word) = match *value {
            Value::Bool(v) => (1, u64::from(v)),
            Value::Int(v) => (2, v as u64),
            Value::UInt(v) => (3, v),
            Value::F32(v) => (4, u64::from(f32_bits(v))),
            Value::F64(v) => (5, f64_bits(v)),
            Value::Str(_) => (6, 0),
        };
        self.word((name.len() as u64) << 8 | tag);
        self.chunks(name.as_bytes());
        match value {
            Value::Str(v) => self.bytes(v.as_bytes()),
            _ => self.word(word),
        }
    }

    pub(crate) fn sim<S: Simulation>(&mut self, sim: &S) {
        sim.inspect(&mut Inspector::new(Sink::Hash(self)));
    }

    pub(crate) fn finish(&self) -> u64 {
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// A hash of a session's state after `tick` ticks: the registered fields
/// (names, order and values), the generator and the held actions. Written
/// as `TICK HASH` with the hash in 16 hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Checkpoint {
    /// Ticks run when it was taken (the state before tick `tick` runs).
    pub tick: u64,
    pub hash: u64,
}

impl fmt::Display for Checkpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:016x}", self.tick, self.hash)
    }
}

/// Where a run stopped matching the checkpoints of the replay it plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    /// The first checkpoint that did not match.
    pub tick: u64,
    pub recorded: u64,
    pub actual: u64,
    /// The checkpoint before it, if one matched.
    pub last_match: Option<u64>,
}

/// Names the ticks to look at; the hashes are in the fields.
impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            tick, last_match, ..
        } = *self;
        if tick == 0 {
            return f.write_str(
                "state differs from the replay before the first tick: setup, settings or \
                 the simulation code changed",
            );
        }
        let from = last_match.unwrap_or(0);
        write!(
            f,
            "state diverged from the replay at checkpoint {tick}: one of ticks {from}..={} \
             ran differently",
            tick - 1
        )?;
        match last_match {
            Some(m) => write!(f, " (checkpoint {m} matched)"),
            None => Ok(()),
        }
    }
}

/// Where two sessions first differ (see [`crate::Session::compare`]): the
/// first tick boundary with different state, and what differs there.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    /// Ticks run: the state after tick `tick - 1` differs.
    pub tick: u64,
    /// From the baseline to this run: `@held` (the held actions) and
    /// `@rng` (the generator's state) if they differ, then the fields in
    /// registration order.
    pub changes: Vec<Change>,
}

/// `state first differs at tick 91 (tick 90 ran differently): box.x: 205 ->
/// 199.5, …`, at most 8 changes.
impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MAX: usize = 8;
        match self.tick {
            0 => f.write_str("state differs before the first tick (setup or settings)")?,
            t => write!(
                f,
                "state first differs at tick {t} (tick {} ran differently)",
                t - 1
            )?,
        }
        for (i, change) in self.changes.iter().take(MAX).enumerate() {
            f.write_str(if i == 0 { ": " } else { ", " })?;
            change.fmt(f)?;
        }
        if self.changes.len() > MAX {
            write!(f, ", … ({} more)", self.changes.len() - MAX)?;
        }
        Ok(())
    }
}

/// The registered fields of a simulation, in registration order, e.g. to
/// assert on in tests or to report. Displays as `name=value` lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    fields: Vec<(String, Value)>,
}

impl State {
    /// The fields `sim` registers. Panics on a name registered twice.
    pub fn of<S: Simulation>(sim: &S) -> Self {
        Self::collect(sim, None)
    }

    /// `State::of(sim).select(patterns)`, without copying the fields that
    /// are not selected (fast for one entity of a large world).
    pub fn of_selected<S: Simulation, P: AsRef<str>>(
        sim: &S,
        patterns: &[P],
    ) -> Result<Self, SimError> {
        let patterns: Vec<&str> = patterns.iter().map(AsRef::as_ref).collect();
        let state = Self::collect(sim, Some(&patterns));
        match patterns
            .iter()
            .find(|p| !state.fields.iter().any(|(n, _)| matches(n, p)))
        {
            None => Ok(state),
            Some(missing) => {
                let all = Self::of(sim);
                Err(all.unknown(missing))
            }
        }
    }

    fn collect<S: Simulation>(sim: &S, only: Option<&[&str]>) -> Self {
        let mut fields = Vec::new();
        sim.inspect(&mut Inspector::new(Sink::Collect {
            fields: &mut fields,
            only,
        }));
        let mut seen = BTreeSet::new();
        for (name, _) in &fields {
            assert!(
                seen.insert(name.as_str()),
                "state field {name:?} is registered twice"
            );
        }
        Self { fields }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Fields in registration order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.fields.iter().map(|(n, v)| (n.as_str(), v))
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// The fields matching any of `patterns`, in registration order. A
    /// pattern is a field name, a group (`player` selects `player.x`,
    /// `player.hp`, …) or `*` for everything. A pattern that matches nothing
    /// is an error listing the field names.
    pub fn select<P: AsRef<str>>(&self, patterns: &[P]) -> Result<Self, SimError> {
        if let Some(missing) = patterns
            .iter()
            .map(AsRef::as_ref)
            .find(|p| !self.fields.iter().any(|(n, _)| matches(n, p)))
        {
            return Err(self.unknown(missing));
        }
        Ok(Self {
            fields: self
                .fields
                .iter()
                .filter(|(n, _)| patterns.iter().any(|p| matches(n, p.as_ref())))
                .cloned()
                .collect(),
        })
    }

    /// The error for a pattern that matches no field, with the closest
    /// field or group name as a suggestion.
    fn unknown(&self, pattern: &str) -> SimError {
        let mut names: Vec<&str> = Vec::new();
        for (name, _) in &self.fields {
            let mut prefix = name.as_str();
            names.push(prefix);
            while let Some((group, _)) = prefix.rsplit_once('.') {
                names.push(group);
                prefix = group;
            }
        }
        SimError::UnknownField {
            name: pattern.into(),
            fields: self.summary(),
            suggestion: crate::diag::suggest(pattern, names).map(String::from),
        }
    }

    /// The field names for error messages: each top-level group as
    /// `group.*`, at most 20 entries.
    fn summary(&self) -> String {
        const MAX: usize = 20;
        if self.fields.is_empty() {
            return "none; implement Simulation::inspect".into();
        }
        let mut names: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for (name, _) in &self.fields {
            let shown = match name.split_once('.') {
                Some((group, _)) => format!("{group}.*"),
                None => name.clone(),
            };
            if seen.insert(shown.clone()) {
                names.push(shown);
            }
        }
        let mut out = names[..names.len().min(MAX)].join(", ");
        if names.len() > MAX {
            let _ = write!(out, ", … ({} more)", names.len() - MAX);
        }
        out
    }

    /// What changed from `self` to `other`: fields whose value differs, then
    /// fields only one of them has, each in registration order.
    pub fn diff(&self, other: &State) -> Vec<Change> {
        let mut changes = Vec::new();
        for (name, before) in &self.fields {
            let after = other.get(name);
            if after != Some(before) {
                changes.push(Change {
                    name: name.clone(),
                    before: Some(before.clone()),
                    after: after.cloned(),
                });
            }
        }
        for (name, after) in &other.fields {
            if self.get(name).is_none() {
                changes.push(Change {
                    name: name.clone(),
                    before: None,
                    after: Some(after.clone()),
                });
            }
        }
        changes
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, value) in &self.fields {
            writeln!(f, "{name}={value}")?;
        }
        Ok(())
    }
}

/// One field that differs between two [`State`]s; `None` where a state
/// lacks the field. Displays as `name: before -> after`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub name: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |v: &Option<Value>| v.as_ref().map_or("(none)".into(), Value::to_string);
        write!(
            f,
            "{}: {} -> {}",
            self.name,
            show(&self.before),
            show(&self.after)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Setup, Tick};

    struct Fields {
        values: Vec<Value>,
    }

    impl Simulation for Fields {
        fn new(_: &mut Setup<'_>) -> Self {
            Fields { values: Vec::new() }
        }
        fn step(&mut self, _: &mut Tick<'_>) {}
        fn inspect(&self, s: &mut Inspector<'_>) {
            for (i, v) in self.values.iter().enumerate() {
                s.field(&format!("f{i}"), v.clone());
            }
        }
    }

    fn hash(values: &[Value]) -> u64 {
        let mut h = StateHasher::new();
        h.sim(&Fields {
            values: values.to_vec(),
        });
        h.finish()
    }

    #[test]
    fn values_compare_by_bits_with_one_nan() {
        assert_eq!(Value::F32(f32::NAN), Value::F32(-f32::NAN));
        assert_ne!(Value::F32(0.0), Value::F32(-0.0));
        assert_ne!(Value::Int(1), Value::UInt(1));
        assert_eq!(
            hash(&[Value::F64(f64::NAN)]),
            hash(&[Value::F64(-f64::NAN)])
        );
        assert_ne!(hash(&[Value::F32(0.0)]), hash(&[Value::F32(-0.0)]));
    }

    #[test]
    fn hash_covers_types_order_and_string_boundaries() {
        let a = hash(&[Value::Int(1), Value::Bool(true)]);
        assert_ne!(a, hash(&[Value::UInt(1), Value::Bool(true)]));
        assert_ne!(a, hash(&[Value::Bool(true), Value::Int(1)]));
        assert_ne!(
            hash(&["ab".into(), "c".into()]),
            hash(&["a".into(), "bc".into()])
        );
        assert_ne!(hash(&["".into()]), hash(&[]));
    }

    /// The hash is part of the replay format: it must not change.
    #[test]
    fn hash_is_stable() {
        assert_eq!(StateHasher::new().finish(), 0xd1fb_b6ee_e582_40f0);
        assert_eq!(
            hash(&[Value::F32(1.5), Value::Str("knight".into()), Value::Int(-3)]),
            0xbbdd_abc7_b7af_40de
        );
    }

    struct Nested;

    impl Simulation for Nested {
        fn new(_: &mut Setup<'_>) -> Self {
            Nested
        }
        fn step(&mut self, _: &mut Tick<'_>) {}
        fn inspect(&self, s: &mut Inspector<'_>) {
            s.group("player", |s| {
                s.field("hp", 3u32);
                s.field("name", "knight");
            });
            s.list("enemy", [[1.0f32, 2.0], [3.0, 4.0]], |s, e| {
                s.field("x", e[0]);
                s.field("y", e[1]);
            });
            s.field("score.total", -7i64);
        }
    }

    #[test]
    fn groups_and_lists_name_their_fields() {
        let state = State::of(&Nested);
        assert_eq!(
            state.to_string(),
            "player.hp=3\nplayer.name=\"knight\"\nenemy.0.x=1\nenemy.0.y=2\n\
             enemy.1.x=3\nenemy.1.y=4\nenemy.len=2\nscore.total=-7\n"
        );
        for patterns in [&["enemy.1", "player.hp"][..], &["*"], &["score"]] {
            assert_eq!(
                State::of_selected(&Nested, patterns),
                state.select(patterns),
                "{patterns:?}"
            );
        }
        assert_eq!(
            State::of_selected(&Nested, &["enemy.2"]).unwrap_err(),
            state.select(&["enemy.2"]).unwrap_err()
        );
        let mut h = StateHasher::new();
        h.sim(&Nested);
        assert_eq!(
            h.finish(),
            0x0e2c_7198_0c01_1bc7,
            "pinned: the hash is part of the replay format"
        );
    }

    #[test]
    #[should_panic(expected = "invalid state field name \"a b\"")]
    fn rejects_bad_names() {
        let mut fields = Vec::new();
        Inspector::new(Sink::Collect {
            fields: &mut fields,
            only: None,
        })
        .field("a b", 1);
    }

    #[test]
    fn checks_names() {
        let ok = valid_name;
        for name in ["x", "player.hp", "enemy.0.x", "çıktı", "a-b_c"] {
            assert!(ok(name), "{name}");
        }
        for name in [
            "",
            ".x",
            "x.",
            "a..b",
            "a=b",
            "a,b",
            "a*",
            "tab\t",
            "nb\u{a0}sp",
        ] {
            assert!(!ok(name), "{name:?}");
        }
    }

    #[test]
    fn summary_collapses_groups() {
        let state = State {
            fields: ["x", "enemy.0.x", "enemy.0.y", "enemy.len", "hp"]
                .into_iter()
                .map(|n| (n.to_string(), Value::Int(0)))
                .collect(),
        };
        assert_eq!(state.summary(), "x, enemy.*, hp");
        assert_eq!(
            state.select(&["mana"]).unwrap_err().to_string(),
            "unknown state field \"mana\" (fields: x, enemy.*, hp)"
        );
        assert_eq!(
            State::default().summary(),
            "none; implement Simulation::inspect"
        );
    }
}
