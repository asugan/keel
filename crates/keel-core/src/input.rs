//! Named input actions, applied at tick boundaries.
//!
//! A simulation declares the actions it reads (`"left"`, `"jump"`, …) in
//! [`crate::Simulation::ACTIONS`]. Keyboards, scripts and replays only ever
//! press and release those actions; the simulation never sees a key code.

use crate::SimError;

/// Most actions one simulation can declare.
pub const MAX_ACTIONS: usize = 64;

/// An action by its index in [`crate::Simulation::ACTIONS`]. Use names in
/// most code; ids are for hot loops and recorded input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Action(u8);

impl Action {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }

    fn bit(self) -> u64 {
        1 << self.0
    }
}

/// A change to one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Press,
    Release,
}

/// The validated action names of a simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actions {
    names: &'static [&'static str],
}

impl Actions {
    /// Checks that there are at most [`MAX_ACTIONS`] names, each unique,
    /// non-empty and without whitespace (they appear in scripts and reports).
    pub fn new(names: &'static [&'static str]) -> Result<Self, SimError> {
        if names.len() > MAX_ACTIONS {
            return Err(SimError::TooManyActions(names.len()));
        }
        for (i, name) in names.iter().enumerate() {
            if name.is_empty() || name.chars().any(char::is_whitespace) {
                return Err(SimError::InvalidActionName(name.to_string()));
            }
            if names[..i].contains(name) {
                return Err(SimError::DuplicateAction(name.to_string()));
            }
        }
        Ok(Self { names })
    }

    pub fn find(&self, name: &str) -> Option<Action> {
        self.names
            .iter()
            .position(|n| *n == name)
            .map(|i| Action(i as u8))
    }

    /// Like [`Actions::find`], with an error that lists the declared names.
    pub fn get(&self, name: &str) -> Result<Action, SimError> {
        self.find(name).ok_or_else(|| SimError::UnknownAction {
            name: name.to_string(),
            declared: crate::error::name_list(self.names),
            suggestion: crate::diag::suggest(name, self.names.iter().copied()).map(String::from),
        })
    }

    pub fn name(&self, action: Action) -> &'static str {
        self.names[action.index()]
    }

    pub fn names(&self) -> &'static [&'static str] {
        self.names
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Every action, in declaration order.
    pub fn iter(&self) -> impl Iterator<Item = Action> + use<> {
        (0..self.names.len() as u8).map(Action)
    }
}

/// Something that names an action: its name or its [`Action`] id.
pub trait ActionRef: Copy {
    fn resolve(self, actions: &Actions) -> Result<Action, SimError>;
}

impl ActionRef for &str {
    fn resolve(self, actions: &Actions) -> Result<Action, SimError> {
        actions.get(self)
    }
}

impl ActionRef for Action {
    fn resolve(self, actions: &Actions) -> Result<Action, SimError> {
        if self.index() < actions.len() {
            Ok(self)
        } else {
            Err(SimError::UnknownAction {
                name: format!("#{}", self.index()),
                declared: crate::error::name_list(actions.names),
                suggestion: None,
            })
        }
    }
}

/// Held actions plus what changed during the current tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct InputState {
    held: u64,
    pressed: u64,
    released: u64,
}

impl InputState {
    /// Starts a tick: keeps what is held, forgets last tick's changes.
    pub(crate) fn next_tick(self) -> Self {
        Self {
            held: self.held,
            ..Self::default()
        }
    }

    /// Pressing a held action or releasing a free one does nothing, so key
    /// repeat cannot cause extra presses. A press and a release in the same
    /// tick (a tap) leave the action pressed and released but not held.
    /// Returns whether the edge changed anything.
    pub(crate) fn apply(&mut self, action: Action, edge: Edge) -> bool {
        let bit = action.bit();
        match edge {
            Edge::Press if self.held & bit == 0 => {
                self.held |= bit;
                self.pressed |= bit;
                true
            }
            Edge::Release if self.held & bit != 0 => {
                self.held &= !bit;
                self.released |= bit;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn held_bits(&self) -> u64 {
        self.held
    }
}

/// What the player is doing during one tick.
///
/// Methods take an action name or [`Action`] and panic on an undeclared
/// action, so a typo fails the first test that reaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    actions: Actions,
    state: InputState,
}

impl Input {
    pub(crate) fn new(actions: Actions, state: InputState) -> Self {
        Self { actions, state }
    }

    fn bit(&self, action: impl ActionRef) -> u64 {
        match action.resolve(&self.actions) {
            Ok(action) => action.bit(),
            Err(err) => panic!("{err}"),
        }
    }

    /// Down during this tick.
    pub fn held(&self, action: impl ActionRef) -> bool {
        self.state.held & self.bit(action) != 0
    }

    /// Went down at the start of this tick (also true for a tap).
    pub fn pressed(&self, action: impl ActionRef) -> bool {
        self.state.pressed & self.bit(action) != 0
    }

    /// Went up at the start of this tick.
    pub fn released(&self, action: impl ActionRef) -> bool {
        self.state.released & self.bit(action) != 0
    }

    /// -1, 0 or 1 from two opposing actions, e.g. `axis("left", "right")`.
    pub fn axis(&self, negative: impl ActionRef, positive: impl ActionRef) -> f32 {
        f32::from(i8::from(self.held(positive)) - i8::from(self.held(negative)))
    }

    pub fn actions(&self) -> Actions {
        self.actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &["left", "right", "jump"];

    fn input(state: InputState) -> Input {
        Input::new(Actions::new(NAMES).unwrap(), state)
    }

    #[test]
    fn validates_names() {
        assert!(Actions::new(&[]).unwrap().is_empty());
        assert_eq!(
            Actions::new(&["a", "a"]),
            Err(SimError::DuplicateAction("a".into()))
        );
        assert!(Actions::new(&[""]).is_err());
        assert!(Actions::new(&["move left"]).is_err());
        let many: &'static [&'static str] = Vec::leak(
            (0..=MAX_ACTIONS)
                .map(|i| &*String::leak(format!("a{i}")))
                .collect(),
        );
        assert_eq!(Actions::new(many), Err(SimError::TooManyActions(65)));
        assert!(Actions::new(&many[..MAX_ACTIONS]).is_ok());
    }

    #[test]
    fn unknown_names_list_the_declared_ones() {
        let err = Actions::new(NAMES).unwrap().get("jmup").unwrap_err();
        assert_eq!(
            err.to_string(),
            "unknown action \"jmup\"; did you mean \"jump\"? (declared: left, right, jump)"
        );
    }

    #[test]
    fn press_hold_release() {
        let actions = Actions::new(NAMES).unwrap();
        let jump = actions.get("jump").unwrap();
        let mut state = InputState::default();
        state.apply(jump, Edge::Press);
        let i = input(state);
        assert!(i.held("jump") && i.pressed("jump") && !i.released("jump"));
        assert!(i.held(jump));

        let mut state = state.next_tick();
        state.apply(jump, Edge::Press); // key repeat: no new press
        let i = input(state);
        assert!(i.held("jump") && !i.pressed("jump"));

        let mut state = state.next_tick();
        state.apply(jump, Edge::Release);
        let i = input(state);
        assert!(!i.held("jump") && i.released("jump"));
    }

    #[test]
    fn a_tap_within_one_tick_is_seen() {
        let jump = Actions::new(NAMES).unwrap().get("jump").unwrap();
        let mut state = InputState::default();
        state.apply(jump, Edge::Press);
        state.apply(jump, Edge::Release);
        let i = input(state);
        assert!(i.pressed("jump") && i.released("jump") && !i.held("jump"));
        assert_eq!(state.next_tick(), InputState::default());
    }

    #[test]
    fn axis_cancels_opposites() {
        let actions = Actions::new(NAMES).unwrap();
        let mut state = InputState::default();
        assert_eq!(input(state).axis("left", "right"), 0.0);
        state.apply(actions.get("left").unwrap(), Edge::Press);
        assert_eq!(input(state).axis("left", "right"), -1.0);
        state.apply(actions.get("right").unwrap(), Edge::Press);
        assert_eq!(input(state).axis("left", "right"), 0.0);
    }

    #[test]
    #[should_panic(expected = "unknown action \"jmup\"")]
    fn reading_an_undeclared_action_panics() {
        input(InputState::default()).held("jmup");
    }
}
