//! Pointers: a floating joystick and an on-screen button, as Last Ember
//! uses them, driven through sessions, replays and scenarios.

use keel_core::{
    Code, Inspector, PointerEvent, Rect, Replay, Scenario, Session, Setup, SimConfig, Simulation,
    Tick, Value, geom,
};

const PAUSE: Rect = Rect {
    position: [440.0, 0.0],
    size: [40.0, 30.0],
};
/// A drag this long gives full speed.
const STICK: f32 = 24.0;
const SPEED: f32 = 60.0;

#[derive(Debug, Clone)]
struct Stick {
    player: [f32; 2],
    paused: bool,
}

impl Simulation for Stick {
    fn new(_: &mut Setup<'_>) -> Self {
        Self {
            player: [240.0, 150.0],
            paused: false,
        }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        let input = tick.input;
        if input.pressed_in(PAUSE) {
            self.paused = !self.paused;
        }
        if self.paused {
            return;
        }
        // The joystick is the first pointer that went down in the left half.
        let stick = input
            .pointers()
            .find(|p| p.held && p.start[0] < 240.0)
            .map(|p| {
                let drag = [p.position[0] - p.start[0], p.position[1] - p.start[1]];
                geom::clamp_length(drag.map(|v| v / STICK), 1.0)
            })
            .unwrap_or([0.0, 0.0]);
        for (p, v) in self.player.iter_mut().zip(stick) {
            *p += v * SPEED * tick.dt32();
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("player", |s| {
            s.field("x", self.player[0]);
            s.field("y", self.player[1]);
        });
        s.field("paused", self.paused);
    }
}

fn session() -> Session<Stick> {
    Session::new(SimConfig::new(0)).unwrap()
}

#[test]
fn a_tap_on_the_button_toggles_once() {
    let mut s = session();
    s.pointer_down(0, [450.0, 10.0]).unwrap();
    s.run(1);
    assert!(s.sim().paused);
    s.run(30); // still held: no second press
    assert!(s.sim().paused);
    s.pointer_up(0).unwrap();
    s.run(1);
    assert!(s.sim().paused);

    // A tap within one tick: pressed and released, never held.
    s.pointer_down(0, [479.0, 29.0]).unwrap();
    s.pointer_up(0).unwrap();
    s.run(1);
    assert!(!s.sim().paused);

    // Sliding onto the button, or going down just outside it, is no tap.
    s.pointer_down(0, [430.0, 10.0]).unwrap();
    s.run(1);
    s.pointer_move(0, [450.0, 10.0]).unwrap();
    s.run(1);
    s.pointer_up(0).unwrap();
    s.pointer_down(1, [480.0, 10.0]).unwrap();
    s.run(1);
    assert!(!s.sim().paused);
}

#[test]
fn the_joystick_moves_with_the_drag_and_stops_on_release() {
    let mut s = session();
    s.pointer_down(0, [100.0, 200.0]).unwrap();
    s.run(1);
    assert_eq!(s.sim().player, [240.0, 150.0], "no drag yet");
    s.pointer_move(0, [112.0, 200.0]).unwrap(); // half a stick right
    s.run(60);
    assert_eq!(s.state().get("player.x"), Some(&Value::F32(270.0)));
    s.pointer_move(0, [100.0, 100.0]).unwrap(); // far up: full speed
    s.run(60);
    let y = s.sim().player[1];
    assert!((y - 90.0).abs() < 1e-3, "{y}");
    s.pointer_up(0).unwrap();
    s.run(60);
    assert!((s.sim().player[1] - 90.0).abs() < 1e-3);
}

#[test]
fn a_second_finger_taps_while_the_first_steers() {
    let mut s = session();
    s.pointer_down(0, [100.0, 200.0]).unwrap();
    s.run(1);
    s.pointer_move(0, [124.0, 200.0]).unwrap();
    s.run(30);
    s.pointer_down(1, [460.0, 15.0]).unwrap();
    s.pointer_up(1).unwrap();
    s.run(30);
    assert!(s.sim().paused);
    assert_eq!(
        s.sim().player[0],
        270.0,
        "30 ticks at full speed, then paused"
    );
}

#[test]
fn replays_reproduce_pointer_runs() {
    let mut s = session();
    s.pointer_down(0, [100.0, 200.0]).unwrap();
    s.run(5);
    for x in [101.0, 105.5, 109.25] {
        s.pointer_move(0, [x, 199.0]).unwrap(); // only the last counts
    }
    s.run(5);
    s.pointer_down(2, [450.0, 5.0]).unwrap();
    s.pointer_up(2).unwrap();
    s.pointer_up(0).unwrap();
    s.run(5);
    let replay = s.replay();
    let text = replay.to_string();
    assert!(
        text.contains(
            "\n0 +pointer@100,200\n5 pointer@109.25,199\n10 +pointer2@450,5 -pointer2 -pointer\n"
        ),
        "{text}"
    );
    assert_eq!(s.inputs_applied(), 5);

    let again = text.parse::<Replay>().unwrap().run::<Stick>().unwrap();
    assert_eq!(again.sim().player, s.sim().player);
    assert_eq!(again.checkpoints(), s.checkpoints());
}

#[test]
fn checkpoints_cover_held_pointers_only() {
    let plain = session();
    let mut lifted = session();
    lifted.pointer_down(0, [300.0, 200.0]).unwrap(); // right half: no joystick
    lifted.run(1);
    let mut held = lifted.clone();
    lifted.pointer_up(0).unwrap();
    lifted.run(1);
    held.run(1);
    let mut plain = plain;
    plain.run(2);
    // A pointer that went up leaves nothing behind, so runs that never
    // touch pointers keep the hashes they had before pointers existed.
    assert_eq!(lifted.checkpoint(), plain.checkpoint());
    assert_ne!(held.checkpoint(), plain.checkpoint());

    let difference = held.difference(&plain).unwrap();
    assert_eq!(
        difference.to_string(),
        "state first differs at tick 2 (tick 1 ran differently): @pointers: \"\" -> \"0@300,200\""
    );
}

#[test]
fn losing_focus_lifts_every_pointer() {
    let mut s = session();
    s.pointer_down(0, [100.0, 200.0]).unwrap();
    s.pointer_down(3, [300.0, 200.0]).unwrap();
    s.run(1);
    s.release_all();
    s.run(1);
    let replay = s.replay().to_string();
    assert!(replay.contains("\n1 -pointer -pointer3\n"), "{replay}");
    assert_eq!(s.inputs_applied(), 4);
}

#[test]
fn bad_pointers_are_e211() {
    let mut s = session();
    let err = s.pointer_down(4, [0.0, 0.0]).unwrap_err();
    assert_eq!(err.code(), Code::BAD_POINTER);
    assert_eq!(
        err.to_string(),
        "pointer 4 does not exist: there are 4, numbered from 0"
    );
    let err = s.pointer_move(0, [f32::NAN, 1.0]).unwrap_err();
    assert_eq!(err.code(), Code::BAD_POINTER);
    assert_eq!(
        err.to_string(),
        "pointer 0 at [NaN, 1.0]: positions must be finite"
    );
    s.run(2);
    let err = s.schedule_pointer(1, 0, PointerEvent::Up).unwrap_err();
    assert_eq!(err.code(), Code::PAST_TICK);
}

#[test]
fn scenarios_tap_and_drag() {
    let text = "keel-scenario 1\n\
                0 +pointer@100,200\n\
                1 pointer@124,200\n\
                61 -pointer\n\
                90 +pointer1@450,10 -pointer1\n\
                expect 61 player.x = 300\n\
                expect 91..=end paused = true\n\
                ticks 120\n";
    let err = text.parse::<Scenario>().unwrap_err();
    assert_eq!(
        err.to_string(),
        "line 8: header line \"ticks 120\" after the inputs; headers go first"
    );
    let text = text
        .replace("ticks 120\n", "")
        .replace("keel-scenario 1\n", "keel-scenario 1\nticks 120\n");
    let scenario: Scenario = text.parse().unwrap();
    scenario.run::<Stick>().unwrap();
    assert_eq!(scenario.to_string().parse::<Scenario>().unwrap(), scenario);

    // The same in code.
    Scenario::new(120)
        .pointer(0, 0, PointerEvent::Down([100.0, 200.0]))
        .pointer(1, 0, PointerEvent::Move([124.0, 200.0]))
        .pointer(61, 0, PointerEvent::Up)
        .tap_at(90, [450.0, 10.0])
        .expect(61, "player.x = 300")
        .expect_during(91.., "paused = true")
        .run::<Stick>()
        .unwrap();
}
