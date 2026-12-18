//! Immutable prefab data. The compiler checks every reference in the schedule.

pub struct Prefab {
    pub name: &'static str,
    pub radius: f32,
    pub speed: f32,
    pub hp: u32,
}

pub static SKELETON: Prefab = Prefab {
    name: "skeleton",
    radius: 5.,
    speed: 28.,
    hp: 10,
};
pub static BAT: Prefab = Prefab {
    name: "bat",
    radius: 5.,
    speed: 59.,
    hp: 5,
};
pub static GOLEM: Prefab = Prefab {
    name: "golem",
    radius: 12.,
    speed: 16.,
    hp: 40,
};
pub static KING: Prefab = Prefab {
    name: "ash_king",
    radius: 18.,
    speed: 22.,
    hp: 300,
};

pub struct Wave {
    pub interval_ms: u32,
    pub sequence: &'static [&'static Prefab],
    pub extra: Option<&'static Prefab>,
}

// One row per minute. Start the sequence over at each boundary.
use self::{BAT as B, GOLEM as G, SKELETON as S};
pub static WAVES: [Wave; 5] = [
    Wave {
        interval_ms: 1000,
        sequence: &[&S],
        extra: None,
    },
    Wave {
        interval_ms: 800,
        sequence: &[&S, &S, &B],
        extra: None,
    },
    Wave {
        interval_ms: 600,
        sequence: &[&S, &B, &S, &G],
        extra: None,
    },
    Wave {
        interval_ms: 500,
        sequence: &[&S, &B, &B, &S, &G],
        extra: None,
    },
    Wave {
        interval_ms: 600,
        sequence: &[&B, &S, &G, &S],
        extra: Some(&KING),
    },
];
