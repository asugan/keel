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

mod clock;
mod error;
pub mod input;
pub mod replay;
mod rng;
mod sim;
pub mod state;

pub use clock::FixedClock;
pub use error::SimError;
pub use input::{Action, ActionRef, Actions, Edge, Input, MAX_ACTIONS};
pub use replay::{RecordedInput, Replay};
pub use rng::Rng;
pub use sim::{Session, Setup, SimConfig, Simulation, Tick};
pub use state::{Change, Checkpoint, Divergence, Inspector, State, Value};
