//! Platform-independent core of the Keel engine.
//!
//! Nothing in this crate may depend on a window, GPU or audio device, so every
//! part of it runs in headless tests.

/// Fixed-timestep clock. Turns variable frame times into a whole number of
/// simulation steps so the same inputs always give the same result.
#[derive(Debug, Clone)]
pub struct FixedClock {
    step: f64,
    max_steps: u32,
    accumulator: f64,
    tick: u64,
}

impl FixedClock {
    /// `hz` simulation steps per second. At most `max_steps` steps run per
    /// frame, so a long stall cannot freeze the game catching up.
    pub fn new(hz: u32, max_steps: u32) -> Self {
        assert!(hz > 0, "hz must be positive");
        Self {
            step: 1.0 / f64::from(hz),
            max_steps: max_steps.max(1),
            accumulator: 0.0,
            tick: 0,
        }
    }

    /// Length of one simulation step in seconds.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// Number of simulation steps run so far.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Adds `dt` seconds of real time and returns how many steps to run now.
    pub fn advance(&mut self, dt: f64) -> u32 {
        self.accumulator += dt.max(0.0);
        let mut steps = 0;
        while self.accumulator >= self.step && steps < self.max_steps {
            self.accumulator -= self.step;
            steps += 1;
        }
        if steps == self.max_steps {
            // Drop the backlog instead of spiralling.
            self.accumulator = self.accumulator.min(self.step);
        }
        self.tick += u64::from(steps);
        steps
    }

    /// How far the clock is between the last step and the next one (0..1),
    /// for interpolating what is drawn.
    pub fn alpha(&self) -> f64 {
        (self.accumulator / self.step).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_one_step_per_step_length() {
        let mut clock = FixedClock::new(60, 8);
        assert_eq!(clock.advance(1.0 / 60.0 + 1e-9), 1);
        assert_eq!(clock.tick(), 1);
    }

    #[test]
    fn accumulates_short_frames() {
        let mut clock = FixedClock::new(60, 8);
        assert_eq!(clock.advance(0.01), 0);
        assert_eq!(clock.advance(0.01), 1);
    }

    #[test]
    fn caps_steps_after_a_stall() {
        let mut clock = FixedClock::new(60, 4);
        assert_eq!(clock.advance(10.0), 4);
        // At most one step of the backlog is kept.
        assert_eq!(clock.advance(0.0), 1);
        assert_eq!(clock.advance(0.0), 0);
    }

    #[test]
    fn same_frames_give_same_ticks() {
        let frames = [0.016, 0.017, 0.033, 0.001, 0.016];
        let run = || {
            let mut clock = FixedClock::new(60, 8);
            frames
                .iter()
                .map(|&dt| clock.advance(dt))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
