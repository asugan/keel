//! Platform-independent core of the Keel engine.
//!
//! Nothing in this crate may depend on a window, GPU or audio device, so every
//! part of it runs in headless tests.
//!
//! Game state and rules implement [`Simulation`]; a [`Session`] steps it one
//! fixed tick at a time with named input [`Actions`](Actions) and a seeded
//! [`Rng`]. Windows, rendering and keyboards live in other crates and only
//! read the simulation or press its actions.

mod clock;
mod error;
pub mod input;
mod rng;
mod sim;

pub use clock::FixedClock;
pub use error::SimError;
pub use input::{Action, ActionRef, Actions, Edge, Input, MAX_ACTIONS};
pub use rng::Rng;
pub use sim::{Session, Setup, SimConfig, Simulation, Tick};
