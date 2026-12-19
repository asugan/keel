//! Drive the example itself, including repeated draws on the same view.
#[path = "../../examples/mage.rs"]
#[allow(dead_code)] // The example's main is not the test entry point.
mod mage;

use super::{Frame, Game, Gpu, OffscreenTarget, Painter, Session, context};
use crate::{Edge, SimConfig, sheet};

fn walk() -> Session<mage::Mage> {
    let mut session = Session::new(SimConfig::new(0)).unwrap();
    for (tick, action, edge) in [
        (5, "left", Edge::Press),
        (15, "left", Edge::Release),
        (15, "right", Edge::Press),
        (25, "right", Edge::Release),
        (30, "left", Edge::Press),
    ] {
        session.schedule(tick, action, edge).unwrap();
    }
    session
}

#[test]
fn turning_preserves_the_run_clock_but_restarting_resets_it() {
    let mut session = walk();
    for (tick, left, start) in [
        (5, false, None),
        (6, true, Some(5_u64)),
        (16, false, Some(5)),
        (26, false, None),
        (31, true, Some(30)),
    ] {
        session.run_until(tick);
        let state = session.state();
        assert_eq!(state.get("mage.facing_left"), Some(&left.into()));
        assert_eq!(state.get("mage.running"), Some(&start.is_some().into()));
        assert_eq!(
            state.get("mage.running_since"),
            Some(&start.unwrap_or(0).into())
        );
    }
}

#[test]
fn repeated_draws_match_the_expected_sheet_pixels() {
    let mut session = walk();
    let gpu = Gpu::new_blocking().unwrap();
    let target = OffscreenTarget::new(&gpu, 160, 90);
    let mut painter = Painter::new(&gpu, OffscreenTarget::FORMAT);
    let mut view =
        mage::View::new(&mut context(&gpu, &mut painter, (160, 90)), session.sim()).unwrap();
    let (art, _) = sheet!("mage", "examples/assets/sprites").load().unwrap();

    // At 48 units/s, five ticks move four whole pixels. The run starts at
    // sheet index 4 and advances every six ticks; idle loops on global time.
    for (tick, center, index, left) in [
        (0, 80, 0, false),
        (10, 76, 4, true),
        (15, 72, 5, true),
        (20, 76, 6, false),
        (26, 80, 2, false),
        (35, 76, 4, true),
    ] {
        session.run_until(tick);
        let frame = Frame {
            sim: session.sim(),
            tick,
            alpha: 1.0,
            tick_hz: session.config().tick_hz,
        };
        for draw in 1..=2 {
            view.draw(&mut painter.begin(160, 90), &frame);
            painter.prepare(&gpu);
            let shot = target
                .render(&gpu, painter.clear_color(), |pass| painter.render(pass))
                .unwrap();
            for y in 0..24 {
                for x in 0..24 {
                    let pixel = art.pixel(index * 24 + if left { 23 - x } else { x }, y);
                    let expected = if pixel[3] == 0 {
                        [0x22, 0x23, 0x37, 255]
                    } else {
                        pixel
                    };
                    let actual = shot.pixel(center - 12 + x, 45 - 12 + y);
                    assert!(
                        actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                        "tick {tick}, draw {draw}, ({x},{y}): {actual:?} != {expected:?}"
                    );
                }
            }
        }
    }
}
