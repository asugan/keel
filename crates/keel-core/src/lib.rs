//! Platform-independent core of the Keel engine.
//!
//! Nothing in this crate may depend on a window, GPU or audio device, so every
//! part of it runs in headless tests.
//!
//! Game state and rules implement [`Simulation`]; a [`Session`] steps it one
//! fixed tick at a time with named input [`Actions`] and a seeded
//! [`Rng`]. Windows, rendering and keyboards live in other crates and only
//! read the simulation or press its actions.
//!
//! A session records its input; [`Session::replay`] turns a run into a
//! plain-text [`Replay`] that reproduces it exactly.
//!
//! A simulation names its state fields in [`Simulation::inspect`]. Tests and
//! tools read them as a [`State`]; [`Checkpoint`]s hash them, and replays
//! carry checkpoints so playback reports where a run stops matching.
//!
//! A [`Scenario`] is input plus expectations on state fields, in plain text
//! like a replay; a run reports the first tick each expectation fails at.
//! [`Session::compare`] steps two sessions side by side and reports the
//! first tick and the fields where they differ.
//!
//! [`geom`] has the maths game rules need: [`Circle`] and [`Rect`] hit
//! tests, [`geom::nearest`], movement helpers and a [`geom::rotate`] that
//! gives the same bits on every platform.
//!
//! A simulation plays declared sounds by name ([`Tick::play`]); sessions
//! count them, so tests check sounds without an audio device. [`SoundData`]
//! reads WAV files and [`Mixer`] mixes them for audio output.
//!
//! [`SheetData`] reads and validates sprite sheet metadata (Aseprite's JSON
//! Array export): frames, durations and named clips, timed in simulation
//! milliseconds.

mod clock;
pub mod diag;
mod error;
pub mod geom;
pub mod input;
mod json;
pub mod replay;
mod rng;
pub mod scenario;
pub mod sheet;
mod sim;
pub mod sound;
pub mod state;

pub use clock::FixedClock;
pub use diag::{Code, Diagnostic};
pub use error::SimError;
pub use geom::{Circle, Rect};
pub use input::{
    Action, ActionRef, Actions, Edge, Input, MAX_ACTIONS, MAX_POINTERS, Pointer, PointerEvent,
};
pub use replay::{RecordedInput, RecordedPointer, Replay};
pub use rng::Rng;
pub use scenario::{Expectations, Failure, Scenario};
pub use sheet::{ClipRange, SheetData, SheetFrame};
pub use sim::{Session, Setup, SimConfig, Simulation, Tick};
pub use sound::{Mixer, SoundData, Sounds};
pub use state::{Change, Checkpoint, Difference, Divergence, Inspector, State, Value};
