//! Mouse and touch input as simulation pointers, in the game's units.

use keel_core::{MAX_POINTERS, Session, Simulation};

/// What a pointer is in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The left mouse button.
    Mouse,
    /// A finger, by the platform's touch id.
    Touch(u64),
}

/// Maps window pointers to the simulation's numbered pointers and window
/// pixels to the game's units ([`crate::Game::POINTER_AREA`]).
#[derive(Debug)]
pub(crate) struct Pointers {
    area: Option<[f32; 2]>,
    /// Which source each simulation pointer is, while it is down.
    slots: [Option<Source>; MAX_POINTERS],
    /// The mouse, in window pixels, as last seen.
    cursor: Option<[f64; 2]>,
}

impl Pointers {
    pub(crate) fn new(area: Option<[f32; 2]>) -> Self {
        Self {
            area,
            slots: [None; MAX_POINTERS],
            cursor: None,
        }
    }

    pub(crate) fn cursor_moved<S: Simulation>(
        &mut self,
        session: &mut Session<S>,
        window: [u32; 2],
        at: [f64; 2],
    ) {
        self.cursor = Some(at);
        self.moved(session, Source::Mouse, window, at);
    }

    /// The left button went down or up at the last cursor position.
    pub(crate) fn mouse<S: Simulation>(
        &mut self,
        session: &mut Session<S>,
        window: [u32; 2],
        down: bool,
    ) {
        let Some(at) = self.cursor else { return };
        if down {
            self.down(session, Source::Mouse, window, at);
        } else {
            self.up(session, Source::Mouse, window, at);
        }
    }

    /// A pointer went down: it takes the lowest free number. With all of
    /// them taken it is ignored.
    pub(crate) fn down<S: Simulation>(
        &mut self,
        session: &mut Session<S>,
        source: Source,
        window: [u32; 2],
        at: [f64; 2],
    ) {
        let Some(area) = self.area else { return };
        if self.slot(source).is_some() {
            return;
        }
        let Some(id) = self.slots.iter().position(Option::is_none) else {
            return;
        };
        self.slots[id] = Some(source);
        let id = id as u8;
        let position = to_area(window, area, at);
        session
            .pointer_down(id, position)
            .expect("ids are below MAX_POINTERS and positions finite");
    }

    pub(crate) fn moved<S: Simulation>(
        &mut self,
        session: &mut Session<S>,
        source: Source,
        window: [u32; 2],
        at: [f64; 2],
    ) {
        let (Some(area), Some(id)) = (self.area, self.slot(source)) else {
            return;
        };
        session
            .pointer_move(id, to_area(window, area, at))
            .expect("ids are below MAX_POINTERS and positions finite");
    }

    /// A pointer went up at `at`: moves there first, so a release reports
    /// where it happened.
    pub(crate) fn up<S: Simulation>(
        &mut self,
        session: &mut Session<S>,
        source: Source,
        window: [u32; 2],
        at: [f64; 2],
    ) {
        let Some(id) = self.slot(source) else { return };
        self.moved(session, source, window, at);
        self.slots[usize::from(id)] = None;
        session.pointer_up(id).expect("ids are below MAX_POINTERS");
    }

    /// Forgets every pointer, e.g. when the window loses focus (the
    /// session lifts them with `release_all`).
    pub(crate) fn clear(&mut self) {
        self.slots = [None; MAX_POINTERS];
    }

    fn slot(&self, source: Source) -> Option<u8> {
        self.slots
            .iter()
            .position(|s| *s == Some(source))
            .map(|i| i as u8)
    }
}

/// A window pixel in the game's units, when `area` is fitted to a `window`
/// of that many pixels the way `Draw::fit` does it: centred, as large as
/// fits, with bars on the sides left over. Points in the bars fall outside
/// `0..area`. Rounded to 1/100 of a unit, so replays stay short.
pub(crate) fn to_area(window: [u32; 2], area: [f32; 2], at: [f64; 2]) -> [f32; 2] {
    let [w, h] = window.map(|n| f64::from(n.max(1)));
    let [aw, ah] = area.map(f64::from);
    let scale = (w / aw).min(h / ah);
    let offset = [(w - aw * scale) / 2.0, (h - ah * scale) / 2.0];
    [0, 1].map(|i| {
        let unit = (at[i] - offset[i]) / scale;
        ((unit * 100.0).round() / 100.0) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_core::{Inspector, Setup, SimConfig, Tick};

    const AREA: [f32; 2] = [480.0, 270.0];

    #[test]
    fn maps_through_letterboxing() {
        // 1280×720 is 16:9 like the area: no bars, 8/3 pixels per unit.
        assert_eq!(to_area([1280, 720], AREA, [0.0, 0.0]), [0.0, 0.0]);
        assert_eq!(to_area([1280, 720], AREA, [1280.0, 720.0]), AREA);
        assert_eq!(to_area([1280, 720], AREA, [640.0, 360.0]), [240.0, 135.0]);
        // 844×390, a landscape phone: bars left and right.
        let scale = 390.0 / 270.0;
        let bar = (844.0 - 480.0 * scale) / 2.0;
        assert_eq!(to_area([844, 390], AREA, [bar, 0.0]), [0.0, 0.0]);
        assert_eq!(to_area([844, 390], AREA, [844.0 - bar, 390.0]), AREA);
        assert_eq!(to_area([844, 390], AREA, [422.0, 195.0]), [240.0, 135.0]);
        // The bar on the left is 75.3 pixels, 52.15 units.
        assert_eq!(to_area([844, 390], AREA, [0.0, 195.0]), [-52.15, 135.0]);
        // 800×600: bars above and below.
        assert_eq!(to_area([800, 600], AREA, [400.0, 75.0]), [240.0, 0.0]);
        // Rounded to hundredths.
        assert_eq!(to_area([1280, 720], AREA, [1.0, 1.0]), [0.38, 0.38]);
    }

    #[derive(Debug)]
    struct Touches(Vec<String>);

    impl Simulation for Touches {
        fn new(_: &mut Setup<'_>) -> Self {
            Touches(Vec::new())
        }
        fn step(&mut self, tick: &mut Tick<'_>) {
            for p in tick.input.pointers() {
                self.0.push(format!(
                    "{} {} {:?} {}{}{}",
                    tick.index,
                    p.id,
                    p.position,
                    if p.pressed { "+" } else { "" },
                    if p.held { "h" } else { "" },
                    if p.released { "-" } else { "" },
                ));
            }
        }
        fn inspect(&self, _: &mut Inspector<'_>) {}
    }

    #[test]
    fn fingers_take_the_lowest_free_number() {
        let mut session = Session::<Touches>::new(SimConfig::new(0)).unwrap();
        let mut pointers = Pointers::new(Some(AREA));
        let window = [480, 270];
        pointers.down(&mut session, Source::Touch(7), window, [10.0, 20.0]);
        pointers.down(&mut session, Source::Touch(9), window, [30.0, 40.0]);
        session.step();
        pointers.up(&mut session, Source::Touch(7), window, [11.0, 21.0]);
        session.step();
        pointers.down(&mut session, Source::Touch(3), window, [50.0, 60.0]);
        pointers.moved(&mut session, Source::Touch(9), window, [31.0, 41.0]);
        pointers.moved(&mut session, Source::Touch(9), window, [32.0, 42.0]);
        session.step();
        assert_eq!(
            session.sim().0,
            [
                "0 0 [10.0, 20.0] +h",
                "0 1 [30.0, 40.0] +h",
                "1 0 [11.0, 21.0] -",
                "1 1 [30.0, 40.0] h",
                "2 0 [50.0, 60.0] +h",
                "2 1 [32.0, 42.0] h",
            ]
        );
        assert_eq!(
            session
                .replay()
                .to_string()
                .lines()
                .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
                .collect::<Vec<_>>(),
            [
                "0 +pointer@10,20 +pointer1@30,40",
                "1 pointer@11,21 -pointer",
                "2 +pointer@50,60 pointer1@32,42",
            ]
        );
    }

    #[test]
    fn the_mouse_is_a_pointer_while_its_button_is_down() {
        let mut session = Session::<Touches>::new(SimConfig::new(0)).unwrap();
        let mut pointers = Pointers::new(Some(AREA));
        let window = [960, 540];
        pointers.mouse(&mut session, window, true); // no position yet
        pointers.cursor_moved(&mut session, window, [100.0, 100.0]); // not down
        session.step();
        pointers.mouse(&mut session, window, true);
        session.step();
        pointers.cursor_moved(&mut session, window, [200.0, 100.0]);
        pointers.mouse(&mut session, window, false);
        session.step();
        assert_eq!(
            session.sim().0,
            ["1 0 [50.0, 50.0] +h", "2 0 [100.0, 50.0] -"]
        );
    }

    #[test]
    fn without_an_area_there_are_no_pointers() {
        let mut session = Session::<Touches>::new(SimConfig::new(0)).unwrap();
        let mut pointers = Pointers::new(None);
        pointers.cursor_moved(&mut session, [100, 100], [1.0, 1.0]);
        pointers.mouse(&mut session, [100, 100], true);
        pointers.down(&mut session, Source::Touch(1), [100, 100], [1.0, 1.0]);
        session.step();
        assert!(session.sim().0.is_empty());
        assert_eq!(session.inputs_applied(), 0);
    }
}
