//! Audio output for the sounds a game loads: the runner hands it each
//! sound the simulation plays. Headless runs have none; the session counts
//! the plays instead (`Session::played`).
//!
//! Linux plays through ALSA, browsers through Web Audio. Elsewhere, and
//! when no device opens, the game runs silently and the report says why.

#[cfg(all(target_os = "linux", not(target_arch = "wasm32")))]
#[path = "alsa.rs"]
mod backend;
#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod backend;
#[cfg(not(any(target_os = "linux", target_arch = "wasm32")))]
#[path = "none.rs"]
mod backend;

use crate::sound::LoadedSound;

/// Plays a game's sounds, by their index in `Simulation::SOUNDS`.
pub(crate) struct Audio {
    output: Option<backend::Output>,
    /// Why there is no output, when there is none.
    off: String,
    played: u64,
}

impl Audio {
    /// Opens the output for `sounds`, or `None` if the game loads none (so
    /// games without sound never touch an audio device). `mute` keeps the
    /// device closed.
    pub(crate) fn open(sounds: &[LoadedSound], mute: bool) -> Option<Self> {
        if sounds.is_empty() {
            return None;
        }
        let (output, off) = if mute {
            (None, "muted (--mute)".to_string())
        } else {
            match backend::open(sounds) {
                Ok(output) => (Some(output), String::new()),
                Err(why) => (None, format!("off: {why}")),
            }
        };
        Some(Self {
            output,
            off,
            played: 0,
        })
    }

    /// Plays sound `index` on top of what is playing.
    pub(crate) fn play(&mut self, index: usize) {
        self.played += 1;
        if let Some(output) = &mut self.output {
            output.play(index);
        }
    }

    /// Lets a browser start playing; call from a key, mouse or touch event
    /// (browsers keep audio paused until the player does something).
    pub(crate) fn resume(&self) {
        if let Some(output) = &self.output {
            output.resume();
        }
    }

    /// What plays the sounds, e.g. `alsa default, 48000 Hz`, or why
    /// nothing does.
    pub(crate) fn status(&self) -> String {
        self.output
            .as_ref()
            .map_or_else(|| self.off.clone(), backend::Output::describe)
    }

    /// Sounds the simulation played during the run.
    pub(crate) fn played(&self) -> u64 {
        self.played
    }
}
