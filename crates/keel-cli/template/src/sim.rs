//! The game's state and rules: fixed ticks, named actions, seeded
//! randomness. No window, GPU or wall clock, so it runs headless in tests
//! and scenarios.

use keel_app::{Inspector, Setup, Simulation, Tick};

/// The playing field in world units; the view fits it to the window.
pub const FIELD: [f32; 2] = [320.0, 180.0];
pub const PLAYER_SIZE: f32 = 12.0;
pub const COIN_SIZE: f32 = 8.0;

pub struct World {
    pub player: [f32; 2],
    /// Where the player was before the last tick, for smooth drawing.
    pub previous: [f32; 2],
    pub coin: [f32; 2],
    pub score: u32,
    /// Units per second.
    speed: f32,
}

impl Simulation for World {
    const ACTIONS: &'static [&'static str] = &["left", "right", "up", "down"];
    /// Read once at start: `SPEED=200 cargo run`.
    const SETTINGS: &'static [&'static str] = &["SPEED"];

    fn new(setup: &mut Setup<'_>) -> Self {
        let start = [FIELD[0] / 4.0, FIELD[1] / 2.0];
        Self {
            player: start,
            previous: start,
            coin: [FIELD[0] * 0.75, FIELD[1] / 2.0],
            score: 0,
            speed: setup.setting("SPEED", 120.0),
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let input = tick.input;
        let mut dir = [input.axis("left", "right"), input.axis("up", "down")];
        let len = dir[0].hypot(dir[1]);
        if len > 0.0 {
            dir = [dir[0] / len, dir[1] / len];
        }
        self.previous = self.player;
        let half = PLAYER_SIZE / 2.0;
        for axis in 0..2 {
            let p = self.player[axis] + dir[axis] * self.speed * tick.dt32();
            self.player[axis] = p.clamp(half, FIELD[axis] - half);
        }

        let reach = (PLAYER_SIZE + COIN_SIZE) / 2.0;
        if (0..2).all(|axis| (self.player[axis] - self.coin[axis]).abs() < reach) {
            self.score += 1;
            self.coin = [
                tick.rng.range_f32(COIN_SIZE, FIELD[0] - COIN_SIZE),
                tick.rng.range_f32(COIN_SIZE, FIELD[1] - COIN_SIZE),
            ];
        }
    }

    /// Every field later ticks depend on, in a fixed order. `previous` only
    /// smooths drawing, so it is left out.
    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("player", |s| {
            s.field("x", self.player[0]);
            s.field("y", self.player[1]);
        });
        s.group("coin", |s| {
            s.field("x", self.coin[0]);
            s.field("y", self.coin[1]);
        });
        s.field("score", self.score);
        s.field("speed", self.speed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_app::{Session, SimConfig};

    #[test]
    fn walls_stop_the_player() {
        let mut session = Session::<World>::new(SimConfig::new(0)).unwrap();
        session.press("up").unwrap();
        session.run(120);
        assert_eq!(session.sim().player[1], PLAYER_SIZE / 2.0);
        assert_eq!(session.sim().score, 0);
    }
}
