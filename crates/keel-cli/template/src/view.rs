//! How the game looks: reads the simulation once per displayed frame and
//! draws it. Maps keys to the simulation's actions. Changes no game state.

use keel_app::{Color, Context, Draw, Frame, Game, KeyCode};

use crate::sim::{COIN_SIZE, FIELD, PLAYER_SIZE, World};

pub struct View;

impl Game for View {
    type Sim = World;

    const BINDINGS: &'static [(KeyCode, &'static str)] = &[
        (KeyCode::ArrowLeft, "left"),
        (KeyCode::ArrowRight, "right"),
        (KeyCode::ArrowUp, "up"),
        (KeyCode::ArrowDown, "down"),
        (KeyCode::KeyA, "left"),
        (KeyCode::KeyD, "right"),
        (KeyCode::KeyW, "up"),
        (KeyCode::KeyS, "down"),
    ];

    /// Load images here: `ctx.add_png(include_bytes!("../assets/x.png"), Filter::Nearest)`.
    fn new(_: &mut Context<'_>, _: &World) -> Self {
        View
    }

    /// Back to front; later calls draw on top.
    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        d.clear(Color::from_srgb8(24, 26, 34, 255));
        // From here on, world units: the whole field, as large as fits.
        d.fit(FIELD);
        d.rect([0.0, 0.0], FIELD, Color::from_srgb8(40, 44, 58, 255));
        let centered = |at: [f32; 2], size: f32| [at[0] - size / 2.0, at[1] - size / 2.0];
        d.rect(
            centered(world.coin, COIN_SIZE),
            [COIN_SIZE; 2],
            Color::from_srgb8(242, 201, 76, 255),
        );
        // Between the last two ticks, for smooth motion at any frame rate.
        let player = frame.lerp(world.previous, world.player);
        d.rect(
            centered(player, PLAYER_SIZE),
            [PLAYER_SIZE; 2],
            Color::from_srgb8(94, 196, 255, 255),
        );
        // Text takes anything printable; 8 units tall.
        d.text(
            [4.0, 4.0],
            format_args!("SCORE {}", world.score),
            8.0,
            Color::WHITE,
        );
    }
}
