//! The simulation interface and a headless session that steps it.

use std::collections::BTreeMap;
use std::str::FromStr;

use crate::error::name_list;
use crate::input::{Action, ActionRef, Actions, Edge, Input, InputState, PointerEvent};
use crate::replay::{RecordedInput, RecordedPointer, Replay};
use crate::sound::{SoundLog, Sounds};
use crate::state::{Change, Checkpoint, Difference, Divergence, Inspector, State, StateHasher};
use crate::{MAX_POINTERS, Rng, SimError, Value};

/// Everything besides input that decides how a simulation runs. Recording
/// this with the input is enough to replay a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimConfig {
    pub seed: u64,
    /// Fixed steps per simulated second.
    pub tick_hz: u32,
    settings: BTreeMap<String, String>,
    content: Option<String>,
}

impl SimConfig {
    /// 60 ticks per second, no settings.
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            tick_hz: 60,
            settings: BTreeMap::new(),
            content: None,
        }
    }

    pub fn with_tick_hz(mut self, tick_hz: u32) -> Self {
        self.tick_hz = tick_hz;
        self
    }

    /// Sets a game setting such as `KEEL_SPRITES`. The simulation must
    /// declare it in [`Simulation::SETTINGS`].
    pub fn with_setting(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.settings.insert(name.into(), value.into());
        self
    }

    pub fn setting(&self, name: &str) -> Option<&str> {
        self.settings.get(name).map(String::as_str)
    }

    /// Sets the revision of the game content (levels, balance tables, …) the
    /// simulation is built from, e.g. a hash or version. Replays record it,
    /// and [`Replay::check_content`] refuses a replay made with another one.
    pub fn with_content(mut self, revision: impl Into<String>) -> Self {
        self.content = Some(revision.into());
        self
    }

    /// The content revision, if one was set.
    pub fn content(&self) -> Option<&str> {
        self.content.as_deref()
    }

    /// All settings, sorted by name.
    pub fn settings(&self) -> impl Iterator<Item = (&str, &str)> {
        self.settings.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Seconds per tick.
    pub fn dt(&self) -> f64 {
        1.0 / f64::from(self.tick_hz)
    }
}

/// What [`Simulation::new`] gets.
pub struct Setup<'a> {
    config: &'a SimConfig,
    declared: &'static [&'static str],
    errors: Vec<SimError>,
    /// The session's generator, seeded from [`SimConfig::seed`].
    pub rng: &'a mut Rng,
}

impl Setup<'_> {
    pub fn config(&self) -> &SimConfig {
        self.config
    }

    /// The declared setting `name` parsed as `T`, or `default` when it is
    /// not set. An undeclared name or a value that does not parse makes
    /// [`Session::new`] fail with that error.
    pub fn setting<T: FromStr>(&mut self, name: &str, default: T) -> T {
        self.setting_checked(name, default, std::any::type_name::<T>(), |_| true)
    }

    /// Like [`Setup::setting`], but also validate the parsed value. `expected`
    /// describes the allowed values in diagnostics. Defaults are trusted.
    pub fn setting_checked<T: FromStr>(
        &mut self,
        name: &str,
        default: T,
        expected: &'static str,
        valid: impl FnOnce(&T) -> bool,
    ) -> T {
        if !self.declared.contains(&name) {
            self.errors.push(SimError::UndeclaredSetting {
                name: name.into(),
                declared: name_list(self.declared),
                suggestion: crate::diag::suggest(name, self.declared.iter().copied())
                    .map(String::from),
            });
            return default;
        }
        match self.config.setting(name) {
            None => default,
            Some(value) => value.parse().ok().filter(valid).unwrap_or_else(|| {
                self.errors.push(SimError::BadSetting {
                    name: name.into(),
                    value: value.into(),
                    expected,
                });
                default
            }),
        }
    }
}

/// What [`Simulation::step`] gets.
pub struct Tick<'a> {
    /// The tick being run, counting from 0.
    pub index: u64,
    /// Seconds per tick.
    pub dt: f64,
    pub input: &'a Input,
    pub rng: &'a mut Rng,
    sounds: &'a mut SoundLog,
}

impl Tick<'_> {
    /// Plays the sound `name`, declared in [`Simulation::SOUNDS`], when this
    /// tick runs in a window: `tick.play("hit")`. Playing is an event, not
    /// state, so it never changes checkpoints; [`Session::played`] and
    /// `@sound.hit` in scenarios count the plays. Each call plays it once
    /// more, on top of what is playing.
    ///
    /// # Panics
    ///
    /// On an undeclared name, so a typo fails the first test that reaches
    /// it.
    pub fn play(&mut self, name: &str) {
        self.sounds.play(name);
    }

    /// [`Tick::dt`] as `f32`.
    pub fn dt32(&self) -> f32 {
        self.dt as f32
    }

    /// Simulated seconds at the start of this tick.
    pub fn time(&self) -> f64 {
        self.index as f64 * self.dt
    }
}

/// Game state and rules, without any window, GPU or wall clock.
///
/// Must be deterministic: the result may depend only on the [`SimConfig`],
/// the input of each tick and the generator in [`Setup`] and [`Tick`]. Do not
/// iterate a `HashMap` where order matters.
pub trait Simulation: Sized + 'static {
    /// Input actions the simulation reads, e.g. `&["left", "right", "jump"]`.
    const ACTIONS: &'static [&'static str] = &[];

    /// Settings read with [`Setup::setting`], e.g. `&["KEEL_SPRITES"]`.
    const SETTINGS: &'static [&'static str] = &[];

    /// Sounds played with [`Tick::play`], e.g. `&["shot", "hit"]`. The game
    /// loads a file for each (`ctx.add_sound(sound!("shot"))` in
    /// `keel-app`).
    const SOUNDS: &'static [&'static str] = &[];

    fn new(setup: &mut Setup<'_>) -> Self;

    /// Advances one fixed step.
    fn step(&mut self, tick: &mut Tick<'_>);

    /// Registers the state, field by field, in the same order every time
    /// (no `HashMap` iteration): everything later ticks depend on, not
    /// what is only kept for drawing. Tests and tools read it as a
    /// [`State`]; [`Checkpoint`]s hash it. See [`crate::state`].
    ///
    /// The default registers nothing, so checkpoints then only cover the
    /// tick, the generator and the held actions.
    fn inspect(&self, state: &mut Inspector<'_>) {
        let _ = state;
    }
}

/// No state: for games that only draw.
impl Simulation for () {
    fn new(_: &mut Setup<'_>) -> Self {}
    fn step(&mut self, _: &mut Tick<'_>) {}
}

/// Runs a [`Simulation`] tick by tick, without sleeping, a window or a GPU.
///
/// Input is scheduled for a tick and applied at its start, in the order it
/// was scheduled. [`Session::press`] and [`Session::release`] target the next
/// tick to run, which is how live input enters too.
///
/// The session takes a [`Checkpoint`] at tick 0 and then once per simulated
/// second (see [`Session::set_checkpoint_every`]); they go into
/// [`Session::replay`]. A session made with [`Session::from_replay`] checks
/// the replay's checkpoints as it reaches them (see [`Session::divergence`]).
///
/// ```
/// use keel_core::{Session, SimConfig, Simulation, Setup, Tick};
///
/// struct Walker { x: f32 }
///
/// impl Simulation for Walker {
///     const ACTIONS: &'static [&'static str] = &["left", "right"];
///     fn new(_: &mut Setup<'_>) -> Self { Walker { x: 0.0 } }
///     fn step(&mut self, tick: &mut Tick<'_>) {
///         self.x += tick.input.axis("left", "right") * 60.0 * tick.dt32();
///     }
/// }
///
/// let mut session = Session::<Walker>::new(SimConfig::new(1)).unwrap();
/// session.press("right").unwrap();
/// session.run(30);
/// assert_eq!(session.tick(), 30);
/// assert!((session.sim().x - 30.0).abs() < 1e-3);
/// ```
#[derive(Debug, Clone)]
pub struct Session<S> {
    config: SimConfig,
    actions: Actions,
    sim: S,
    rng: Rng,
    tick: u64,
    input: InputState,
    scheduled: BTreeMap<u64, Vec<(Action, Edge)>>,
    scheduled_pointers: BTreeMap<u64, Vec<(u8, PointerEvent)>>,
    /// Every edge that changed the input, in the order applied.
    recorded: Vec<(u64, Action, Edge)>,
    /// Every pointer event that changed the input, in the order applied.
    recorded_pointers: Vec<RecordedPointer>,
    sounds: SoundLog,
    /// Take a checkpoint when the tick is a multiple of this; 0 for never.
    checkpoint_every: u64,
    /// Checkpoints taken so far, by tick.
    checkpoints: Vec<Checkpoint>,
    /// Checkpoint hashes to reproduce, by tick (from a replay).
    expected: BTreeMap<u64, u64>,
    /// Expected checkpoints that matched, and the last of them.
    matched: u64,
    last_match: Option<u64>,
    divergence: Option<Divergence>,
}

impl<S: Simulation> Session<S> {
    /// Validates the declared actions and the settings in `config`, then
    /// creates the simulation with a generator seeded from `config.seed`.
    pub fn new(config: SimConfig) -> Result<Self, SimError> {
        if config.tick_hz == 0 {
            return Err(SimError::ZeroTickRate);
        }
        let actions = Actions::new(S::ACTIONS)?;
        let sounds = Sounds::new(S::SOUNDS)?;
        if let Some((name, _)) = config
            .settings()
            .find(|(name, _)| !S::SETTINGS.contains(name))
        {
            return Err(SimError::UndeclaredSetting {
                name: name.into(),
                declared: name_list(S::SETTINGS),
                suggestion: crate::diag::suggest(name, S::SETTINGS.iter().copied())
                    .map(String::from),
            });
        }
        let mut rng = Rng::new(config.seed);
        let mut setup = Setup {
            config: &config,
            declared: S::SETTINGS,
            errors: Vec::new(),
            rng: &mut rng,
        };
        let sim = S::new(&mut setup);
        if let Some(err) = setup.errors.into_iter().next() {
            return Err(err);
        }
        let checkpoint_every = u64::from(config.tick_hz);
        let mut session = Self {
            config,
            actions,
            sim,
            rng,
            tick: 0,
            input: InputState::default(),
            scheduled: BTreeMap::new(),
            scheduled_pointers: BTreeMap::new(),
            recorded: Vec::new(),
            recorded_pointers: Vec::new(),
            sounds: SoundLog::new(sounds),
            checkpoint_every,
            checkpoints: Vec::new(),
            expected: BTreeMap::new(),
            matched: 0,
            last_match: None,
            divergence: None,
        };
        session.at_tick_boundary();
        Ok(session)
    }

    /// A session that will play `replay` back: its config, with every
    /// recorded input scheduled. Run it to `replay.ticks` (or use
    /// [`Replay::run`]) to reproduce the recorded run.
    ///
    /// The replay's checkpoints are checked as the session reaches them;
    /// the first that does not match is kept as [`Session::divergence`].
    ///
    /// Fails like [`Session::new`], on an action `S` does not declare, on
    /// an input at or after `replay.ticks` or on a checkpoint after it.
    /// Does not check the content revision; see [`Replay::check_content`].
    pub fn from_replay(replay: &Replay) -> Result<Self, SimError> {
        let mut session = Self::new(replay.config.clone())?;
        for checkpoint in &replay.checkpoints {
            if checkpoint.tick > replay.ticks {
                return Err(SimError::CheckpointAfterEnd {
                    tick: checkpoint.tick,
                    ticks: replay.ticks,
                });
            }
            session.expected.insert(checkpoint.tick, checkpoint.hash);
        }
        if let Some(&recorded) = session.expected.get(&0) {
            let actual = session.checkpoint().hash;
            session.verify(0, recorded, actual);
        }
        for input in &replay.inputs {
            if input.tick >= replay.ticks {
                return Err(SimError::InputAfterEnd {
                    tick: input.tick,
                    ticks: replay.ticks,
                });
            }
            session.schedule(input.tick, input.action.as_str(), input.edge)?;
        }
        for p in &replay.pointers {
            if p.tick >= replay.ticks {
                return Err(SimError::InputAfterEnd {
                    tick: p.tick,
                    ticks: replay.ticks,
                });
            }
            session.schedule_pointer(p.tick, p.pointer, p.event)?;
        }
        Ok(session)
    }

    /// Rebuild a live run with new defaults, including input queued for
    /// future ticks. Like replay, this cannot reproduce `sim_mut` edits.
    /// Old checkpoints do not apply to the new configuration.
    pub fn resimulate(&self, config: SimConfig) -> Result<Self, SimError> {
        let mut replay = self.replay_with(self.tick, Vec::new());
        replay.config = config;
        let mut next = Self::from_replay(&replay)?;
        next.run(self.tick);
        next.scheduled.clone_from(&self.scheduled);
        next.scheduled_pointers.clone_from(&self.scheduled_pointers);
        Ok(next)
    }

    /// The run so far as a [`Replay`]: config, ticks run, every input that
    /// changed something (a press of a held action, such as key repeat, is
    /// left out) and the checkpoints taken, plus one for the current tick.
    /// Input scheduled for later ticks is not included, and neither are
    /// changes made through [`Session::sim_mut`].
    pub fn replay(&self) -> Replay {
        let mut checkpoints = self.checkpoints.clone();
        if checkpoints.last().map(|c| c.tick) != Some(self.tick) {
            checkpoints.push(self.checkpoint());
        }
        self.replay_with(self.tick, checkpoints)
    }

    /// The replay of a run that stopped inside tick [`Session::tick`],
    /// because the simulation panicked there: it runs up to and including
    /// that tick, with the input applied at its start and the checkpoints
    /// taken before it. Playing it back reproduces the panic. Unlike
    /// [`Session::replay`] it does not read the (possibly broken) state.
    pub fn replay_of_unfinished_tick(&self) -> Replay {
        self.replay_with(self.tick + 1, self.checkpoints.clone())
    }

    fn replay_with(&self, ticks: u64, checkpoints: Vec<Checkpoint>) -> Replay {
        Replay {
            config: self.config.clone(),
            ticks,
            checkpoints,
            inputs: self
                .recorded
                .iter()
                .map(|&(tick, action, edge)| RecordedInput {
                    tick,
                    action: self.actions.name(action).to_string(),
                    edge,
                })
                .collect(),
            pointers: self.recorded_pointers.clone(),
        }
    }

    /// Inputs applied so far that changed something, actions and pointers
    /// (the lengths of [`Session::replay`]'s `inputs` and `pointers`).
    pub fn inputs_applied(&self) -> usize {
        self.recorded.len() + self.recorded_pointers.len()
    }

    /// Ticks run so far, which is also the index of the next tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Simulated seconds so far.
    pub fn time(&self) -> f64 {
        self.tick as f64 * self.config.dt()
    }

    pub fn sim(&self) -> &S {
        &self.sim
    }

    /// Direct access for tests and tools. Changes made here are not input,
    /// so a recording of the session will not reproduce them.
    pub fn sim_mut(&mut self) -> &mut S {
        &mut self.sim
    }

    /// The fields the simulation registers (see [`Simulation::inspect`]).
    pub fn state(&self) -> State {
        State::of(&self.sim)
    }

    /// The fields matching `patterns` (see [`State::select`]), without
    /// copying the others.
    pub fn fields<P: AsRef<str>>(&self, patterns: &[P]) -> Result<State, SimError> {
        State::of_selected(&self.sim, patterns)
    }

    /// A hash of the state now: the tick, the generator, the held actions
    /// and pointers and the registered fields.
    pub fn checkpoint(&self) -> Checkpoint {
        let mut hasher = StateHasher::new();
        hasher.word(self.tick);
        hasher.word(self.rng.state());
        hasher.word(self.input.held_bits());
        // Nothing while no pointer is down, so runs without pointers hash
        // as they did before pointers existed.
        for (id, position, start) in self.input.held_pointers() {
            hasher.word(u64::from(id));
            for [x, y] in [position, start] {
                hasher.word(u64::from(x.to_bits()) << 32 | u64::from(y.to_bits()));
            }
        }
        hasher.sim(&self.sim);
        Checkpoint {
            tick: self.tick,
            hash: hasher.finish(),
        }
    }

    /// Checkpoints taken so far, by tick.
    pub fn checkpoints(&self) -> &[Checkpoint] {
        &self.checkpoints
    }

    /// Takes a checkpoint whenever the tick is a multiple of `ticks` from
    /// now on (default: the tick rate, once per simulated second). 0 stops
    /// taking them; [`Session::replay`] still adds one for its last tick.
    pub fn set_checkpoint_every(&mut self, ticks: u64) {
        self.checkpoint_every = ticks;
    }

    /// The first replay checkpoint that did not match (see
    /// [`Session::from_replay`]). Ticks keep running after it.
    pub fn divergence(&self) -> Option<&Divergence> {
        self.divergence.as_ref()
    }

    /// Replay checkpoints reached and matched so far.
    pub fn checkpoints_matched(&self) -> u64 {
        self.matched
    }

    /// How this session's state differs from `baseline`'s, or `None` if
    /// they are at the same tick with the same checkpoint hash. The changes
    /// go from `baseline` to `self` (see [`Difference::changes`]).
    pub fn difference(&self, baseline: &Session<S>) -> Option<Difference> {
        if self.tick == baseline.tick && self.checkpoint().hash == baseline.checkpoint().hash {
            return None;
        }
        let mut changes = Vec::new();
        let mut differs = |name: &str, before: Value, after: Value| {
            if before != after {
                changes.push(Change {
                    name: name.into(),
                    before: Some(before),
                    after: Some(after),
                });
            }
        };
        differs("@tick", baseline.tick.into(), self.tick.into());
        differs(
            "@held",
            baseline.held_names().into(),
            self.held_names().into(),
        );
        differs(
            "@pointers",
            baseline.held_pointers().into(),
            self.held_pointers().into(),
        );
        differs("@rng", baseline.rng.state().into(), self.rng.state().into());
        changes.extend(baseline.state().diff(&self.state()));
        Some(Difference {
            tick: self.tick,
            changes,
        })
    }

    /// Steps this session and `baseline` side by side, from the same tick,
    /// until their state differs or `until` ticks have run, and returns the
    /// first [`Difference`]. Compares checkpoint hashes at every tick, so
    /// it costs a checkpoint per tick for each session.
    ///
    /// ```
    /// use keel_core::{Edge, Inspector, Session, SimConfig, Simulation, Setup, Tick};
    ///
    /// #[derive(Clone)]
    /// struct Walker { x: i32 }
    ///
    /// impl Simulation for Walker {
    ///     const ACTIONS: &'static [&'static str] = &["right"];
    ///     fn new(_: &mut Setup<'_>) -> Self { Walker { x: 0 } }
    ///     fn step(&mut self, tick: &mut Tick<'_>) {
    ///         self.x += i32::from(tick.input.held("right"));
    ///     }
    ///     fn inspect(&self, s: &mut Inspector<'_>) { s.field("x", self.x); }
    /// }
    ///
    /// let mut baseline = Session::<Walker>::new(SimConfig::new(0)).unwrap();
    /// let mut edited = baseline.clone();
    /// baseline.schedule(0, "right", Edge::Press).unwrap();
    /// baseline.schedule(30, "right", Edge::Release).unwrap();
    /// edited.schedule(0, "right", Edge::Press).unwrap();
    /// edited.schedule(20, "right", Edge::Release).unwrap();
    ///
    /// let difference = edited.compare(&mut baseline, 60).unwrap();
    /// assert_eq!(
    ///     difference.to_string(),
    ///     "state first differs at tick 21 (tick 20 ran differently): \
    ///      @held: \"right\" -> \"\", x: 21 -> 20"
    /// );
    /// ```
    pub fn compare(&mut self, baseline: &mut Session<S>, until: u64) -> Option<Difference> {
        loop {
            if let Some(difference) = self.difference(baseline) {
                return Some(difference);
            }
            if self.tick >= until {
                return None;
            }
            self.step();
            baseline.step();
        }
    }

    /// The actions held during the last tick, space-separated.
    fn held_names(&self) -> String {
        let held = self.input.held_bits();
        self.actions
            .iter()
            .filter(|a| held & (1 << a.index()) != 0)
            .map(|a| self.actions.name(a))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The pointers held during the last tick, as `id@x,y` (where it is)
    /// space-separated.
    fn held_pointers(&self) -> String {
        self.input
            .held_pointers()
            .map(|(id, [x, y], _)| format!("{id}@{x},{y}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Takes a checkpoint now if one is due or expected.
    fn at_tick_boundary(&mut self) {
        let tick = self.tick;
        let take = self.checkpoint_every > 0 && tick.is_multiple_of(self.checkpoint_every);
        let expected = self.expected.get(&tick).copied();
        if !take && expected.is_none() {
            return;
        }
        let checkpoint = self.checkpoint();
        if take {
            self.checkpoints.push(checkpoint);
        }
        if let Some(recorded) = expected {
            self.verify(tick, recorded, checkpoint.hash);
        }
    }

    fn verify(&mut self, tick: u64, recorded: u64, actual: u64) {
        if self.divergence.is_some() {
            return;
        }
        if recorded == actual {
            self.matched += 1;
            self.last_match = Some(tick);
        } else {
            self.divergence = Some(Divergence {
                tick,
                recorded,
                actual,
                last_match: self.last_match,
            });
        }
    }

    pub fn config(&self) -> &SimConfig {
        &self.config
    }

    pub fn actions(&self) -> Actions {
        self.actions
    }

    /// The simulation's declared sounds.
    pub fn sound_names(&self) -> Sounds {
        self.sounds.sounds
    }

    /// The sounds the last tick played, in order (a name twice if it played
    /// twice).
    pub fn sounds(&self) -> impl Iterator<Item = &'static str> + '_ {
        let names = self.sounds.sounds.names();
        self.sounds.tick.iter().map(move |&i| names[usize::from(i)])
    }

    /// The same as indices into [`Simulation::SOUNDS`].
    pub fn sound_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.sounds.tick.iter().map(|&i| usize::from(i))
    }

    /// How often sound `name` has played since the session started
    /// (`@sound.NAME` in scenarios). Fails on an undeclared name.
    pub fn played(&self, name: &str) -> Result<u64, SimError> {
        Ok(self.sounds.counts[self.sounds.sounds.get(name)?])
    }

    pub fn rng(&self) -> &Rng {
        &self.rng
    }

    /// Whether `action` was held during the last tick run.
    pub fn held(&self, action: impl ActionRef) -> Result<bool, SimError> {
        let action = action.resolve(&self.actions)?;
        Ok(self.input.held_bits() & (1 << action.index()) != 0)
    }

    /// Presses `action` at the start of the next tick.
    pub fn press(&mut self, action: impl ActionRef) -> Result<(), SimError> {
        self.schedule(self.tick, action, Edge::Press)
    }

    /// Releases `action` at the start of the next tick.
    pub fn release(&mut self, action: impl ActionRef) -> Result<(), SimError> {
        self.schedule(self.tick, action, Edge::Release)
    }

    /// Releases every action and pointer at the start of the next tick,
    /// e.g. when the window loses focus and key-up events will not arrive.
    pub fn release_all(&mut self) {
        let edges = self.scheduled.entry(self.tick).or_default();
        edges.extend(self.actions.iter().map(|a| (a, Edge::Release)));
        let pointers = self.scheduled_pointers.entry(self.tick).or_default();
        pointers.extend((0..MAX_POINTERS as u8).map(|id| (id, PointerEvent::Up)));
    }

    /// Puts pointer `id` down at `position` (in the game's units) at the
    /// start of the next tick.
    pub fn pointer_down(&mut self, id: u8, position: [f32; 2]) -> Result<(), SimError> {
        self.schedule_pointer(self.tick, id, PointerEvent::Down(position))
    }

    /// Moves pointer `id` to `position` at the start of the next tick. Only
    /// the last move before a tick counts.
    pub fn pointer_move(&mut self, id: u8, position: [f32; 2]) -> Result<(), SimError> {
        self.schedule_pointer(self.tick, id, PointerEvent::Move(position))
    }

    /// Lifts pointer `id` at the start of the next tick.
    pub fn pointer_up(&mut self, id: u8) -> Result<(), SimError> {
        self.schedule_pointer(self.tick, id, PointerEvent::Up)
    }

    /// Applies `event` to pointer `id` at the start of tick `tick`, after the
    /// pointer input already scheduled there. A move right after another
    /// move of the same pointer replaces it, so a mouse that sends many
    /// moves per tick records one. Fails for `id` of [`MAX_POINTERS`] or
    /// more and positions that are not finite.
    pub fn schedule_pointer(
        &mut self,
        tick: u64,
        id: u8,
        event: PointerEvent,
    ) -> Result<(), SimError> {
        if tick < self.tick {
            return Err(SimError::PastTick {
                tick,
                next: self.tick,
            });
        }
        if usize::from(id) >= MAX_POINTERS {
            return Err(SimError::BadPointer(format!(
                "pointer {id} does not exist: there are {MAX_POINTERS}, numbered from 0"
            )));
        }
        if let PointerEvent::Down(at) | PointerEvent::Move(at) = event
            && !at.iter().all(|v| v.is_finite())
        {
            return Err(SimError::BadPointer(format!(
                "pointer {id} at {at:?}: positions must be finite"
            )));
        }
        let events = self.scheduled_pointers.entry(tick).or_default();
        if let PointerEvent::Move(_) = event
            && let Some(last) = events.iter_mut().rev().find(|(p, _)| *p == id)
            && let PointerEvent::Move(_) = last.1
        {
            last.1 = event;
        } else {
            events.push((id, event));
        }
        Ok(())
    }

    /// Applies `edge` to `action` at the start of tick `tick`.
    pub fn schedule(
        &mut self,
        tick: u64,
        action: impl ActionRef,
        edge: Edge,
    ) -> Result<(), SimError> {
        if tick < self.tick {
            return Err(SimError::PastTick {
                tick,
                next: self.tick,
            });
        }
        let action = action.resolve(&self.actions)?;
        self.scheduled.entry(tick).or_default().push((action, edge));
        Ok(())
    }

    /// Runs one tick.
    pub fn step(&mut self) {
        let index = self.tick;
        let mut state = self.input.next_tick();
        if let Some(edges) = self.scheduled.remove(&index) {
            for (action, edge) in edges {
                if state.apply(action, edge) {
                    self.recorded.push((index, action, edge));
                }
            }
        }
        if let Some(events) = self.scheduled_pointers.remove(&index) {
            for (pointer, event) in events {
                if state.apply_pointer(pointer, event) {
                    self.recorded_pointers.push(RecordedPointer {
                        tick: index,
                        pointer,
                        event,
                    });
                }
            }
        }
        self.input = state;
        let input = Input::new(self.actions, state);
        self.sounds.tick.clear();
        let mut tick = Tick {
            index,
            dt: self.config.dt(),
            input: &input,
            rng: &mut self.rng,
            sounds: &mut self.sounds,
        };
        self.sim.step(&mut tick);
        self.tick += 1;
        self.at_tick_boundary();
    }

    /// Runs `ticks` ticks.
    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step();
        }
    }

    /// Runs ticks until [`Session::tick`] is `tick` (none if it already is
    /// or has passed it).
    pub fn run_until(&mut self, tick: u64) {
        while self.tick < tick {
            self.step();
        }
    }
}
