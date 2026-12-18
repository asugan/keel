//! Named input actions and pointers, applied at tick boundaries.
//!
//! A simulation declares the actions it reads (`"left"`, `"jump"`, …) in
//! [`crate::Simulation::ACTIONS`]. Keyboards, scripts and replays only ever
//! press and release those actions; the simulation never sees a key code.
//!
//! Pointers (a mouse button or a finger) come with a position in the game's
//! own units, so touch controls and on-screen buttons are tested the same
//! way as keys. The window maps them; see `Game::POINTER_AREA` in
//! `keel-app`.

use crate::{Rect, SimError};

/// Most actions one simulation can declare.
pub const MAX_ACTIONS: usize = 64;

/// Most pointers down at once: the mouse, or fingers on a touch screen.
pub const MAX_POINTERS: usize = 4;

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
    /// non-empty and without whitespace or `@` (they appear in scripts and
    /// reports). `pointer` and `pointer1`, `pointer2`, … are taken by
    /// pointers.
    pub fn new(names: &'static [&'static str]) -> Result<Self, SimError> {
        if names.len() > MAX_ACTIONS {
            return Err(SimError::TooManyActions(names.len()));
        }
        for (i, name) in names.iter().enumerate() {
            if name.is_empty()
                || name.chars().any(|c| c.is_whitespace() || c == '@')
                || pointer_number(name).is_some()
            {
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

/// The number in a pointer's name in replays and scenarios: `pointer` is
/// 0, `pointer2` is 2. `None` for any other name.
pub(crate) fn pointer_number(name: &str) -> Option<u64> {
    let digits = name.strip_prefix("pointer")?;
    if digits.is_empty() {
        return Some(0);
    }
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(digits.parse().unwrap_or(u64::MAX));
    }
    None
}

/// The name of pointer `id` in replays and scenarios.
pub(crate) fn pointer_name(id: u8) -> String {
    if id == 0 {
        "pointer".into()
    } else {
        format!("pointer{id}")
    }
}

/// A change to one pointer. Positions are in the game's units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    /// Goes down (a button press or a finger touching) at a position.
    Down([f32; 2]),
    /// Moves while down.
    Move([f32; 2]),
    /// Goes up where it last was.
    Up,
}

/// A pointer during one tick: held, or released at the start of it. See
/// [`Input::pointers`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    /// Which pointer, `0..MAX_POINTERS`: the mouse is one, each finger on a
    /// touch screen another. Ids are reused once a pointer goes up.
    pub id: u8,
    /// Where it is this tick, in the game's units.
    pub position: [f32; 2],
    /// Where it went down, e.g. the centre of a floating joystick.
    pub start: [f32; 2],
    /// Down during this tick.
    pub held: bool,
    /// Went down at the start of this tick (also true for a tap).
    pub pressed: bool,
    /// Went up at the start of this tick.
    pub released: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PointerState {
    held: bool,
    pressed: bool,
    released: bool,
    position: [f32; 2],
    start: [f32; 2],
}

/// Held actions and pointers plus what changed during the current tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct InputState {
    held: u64,
    pressed: u64,
    released: u64,
    pointers: [PointerState; MAX_POINTERS],
}

impl InputState {
    /// Starts a tick: keeps what is held, forgets last tick's changes.
    pub(crate) fn next_tick(self) -> Self {
        Self {
            held: self.held,
            pointers: self.pointers.map(|p| {
                if p.held {
                    PointerState {
                        pressed: false,
                        released: false,
                        ..p
                    }
                } else {
                    PointerState::default()
                }
            }),
            ..Self::default()
        }
    }

    /// Like actions: a press of a held pointer or a release of a free one
    /// does nothing, and moving a free pointer does nothing. A press and
    /// release in one tick (a tap) leave it pressed and released but not
    /// held. Returns whether the event changed anything. `id` must be below
    /// [`MAX_POINTERS`].
    pub(crate) fn apply_pointer(&mut self, id: u8, event: PointerEvent) -> bool {
        let p = &mut self.pointers[usize::from(id)];
        match event {
            PointerEvent::Down(at) if !p.held => {
                p.held = true;
                p.pressed = true;
                p.position = at;
                p.start = at;
                true
            }
            PointerEvent::Move(at) if p.held && p.position != at => {
                p.position = at;
                true
            }
            PointerEvent::Up if p.held => {
                p.held = false;
                p.released = true;
                true
            }
            _ => false,
        }
    }

    /// Held pointers as `(id, position, start)`, by id.
    pub(crate) fn held_pointers(&self) -> impl Iterator<Item = (u8, [f32; 2], [f32; 2])> + '_ {
        self.pointers
            .iter()
            .enumerate()
            .filter(|(_, p)| p.held)
            .map(|(id, p)| (id as u8, p.position, p.start))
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
#[derive(Debug, Clone, Copy, PartialEq)]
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

    /// The pointers held this tick or released at its start, by id.
    pub fn pointers(&self) -> impl Iterator<Item = Pointer> + '_ {
        (0..MAX_POINTERS as u8).filter_map(|id| self.pointer(id))
    }

    /// Pointer `id` if it is held this tick or was released at its start.
    pub fn pointer(&self, id: u8) -> Option<Pointer> {
        let p = self.state.pointers.get(usize::from(id))?;
        (p.held || p.released).then_some(Pointer {
            id,
            position: p.position,
            start: p.start,
            held: p.held,
            pressed: p.pressed,
            released: p.released,
        })
    }

    /// Whether a pointer went down inside `area` at the start of this tick:
    /// a tap on a button. Only a new press counts, so a finger that slides
    /// onto the button or lifts over it does not.
    pub fn pressed_in(&self, area: Rect) -> bool {
        self.pointers().any(|p| p.pressed && area.contains(p.start))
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
        // Pointer names and `@` are taken by pointer input in replays.
        for name in ["pointer", "pointer0", "pointer12", "tap@"] {
            let names: &'static [&'static str] = Vec::leak(vec![name]);
            assert_eq!(
                Actions::new(names),
                Err(SimError::InvalidActionName(name.into()))
            );
        }
        assert!(Actions::new(&["pointers", "pointer_x", "mypointer"]).is_ok());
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
