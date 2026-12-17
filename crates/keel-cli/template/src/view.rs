//! How the game looks: reads the simulation once per displayed frame and
//! draws it. Maps keys to the simulation's actions. Changes no game state.

use keel_app::{Camera2d, Color, Context, Frame, Game, KeyCode, SpriteBatch, wgpu};

use crate::sim::{COIN_SIZE, FIELD, PLAYER_SIZE, World};

pub struct View {
    batch: SpriteBatch,
}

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

    fn new(ctx: &Context<'_>, _: &World) -> Self {
        Self {
            batch: SpriteBatch::new(ctx.gpu, ctx.surface_format),
        }
    }

    fn clear_color(&self, _: &Frame<'_, World>) -> Color {
        Color::from_srgb8(24, 26, 34, 255)
    }

    fn prepare(&mut self, ctx: &Context<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        // Between the last two ticks, for smooth motion at any frame rate.
        let t = frame.alpha as f32;
        let player = [0, 1]
            .map(|axis| world.previous[axis] + (world.player[axis] - world.previous[axis]) * t);

        let batch = &mut self.batch;
        batch.clear();
        batch.rect([0.0, 0.0], FIELD, Color::from_srgb8(40, 44, 58, 255));
        let centered = |at: [f32; 2], size: f32| [at[0] - size / 2.0, at[1] - size / 2.0];
        batch.rect(
            centered(world.coin, COIN_SIZE),
            [COIN_SIZE; 2],
            Color::from_srgb8(242, 201, 76, 255),
        );
        batch.rect(
            centered(player, PLAYER_SIZE),
            [PLAYER_SIZE; 2],
            Color::from_srgb8(94, 196, 255, 255),
        );

        // Fit the field to the window, letterboxed.
        let (w, h) = ctx.size;
        let scale = (w as f32 / FIELD[0]).min(h as f32 / FIELD[1]);
        let camera = Camera2d::new(
            [FIELD[0] / 2.0, FIELD[1] / 2.0],
            [w as f32 / scale, h as f32 / scale],
        );
        batch.prepare(ctx.gpu, &camera);
    }

    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        self.batch.draw(pass);
    }
}
