//! `--ticks N --screenshot PATH`: the game draws the state after a headless
//! run once, into an offscreen target, without a window. Native only: the
//! readback blocks.

use std::path::Path;

use keel_core::{Code, Diagnostic, Session};
use keel_render::{Gpu, OffscreenTarget, Painter};

use crate::runner::render_error;
use crate::{Config, Context, Frame, Game};

#[cfg(test)]
mod mage_tests;

/// Creates `G` for `session`'s simulation, draws one frame of its current
/// state at `config.width` × `config.height` pixels and saves it to `path`.
/// Returns the adapter's name and any layout failure, keeping the capture.
pub(crate) fn screenshot<G: Game>(
    session: &Session<G::Sim>,
    config: &Config,
    path: &Path,
) -> Result<(String, Option<Diagnostic>), Diagnostic> {
    // wgpu panics instead of failing when WGPU_ADAPTER_NAME matches nothing.
    let gpu = crate::verbose::catch(Gpu::new_blocking)
        .map_err(|panic| Diagnostic::new(Code::NO_ADAPTER, format!("screenshot: {panic}")))?
        .map_err(|err| render_error("screenshot", &err))?;
    let (width, height) = (config.width, config.height);
    let target = OffscreenTarget::new(&gpu, width, height);
    let mut painter = Painter::new(&gpu, OffscreenTarget::FORMAT);
    let size = (width, height);
    let ctx = Context {
        sounds: Some(Vec::new()),
        ..context(&gpu, &mut painter, size)
    };
    let (mut game, _sounds) = crate::new_game::<G>(ctx, session.sim())?;
    let frame = Frame {
        sim: session.sim(),
        tick: session.tick(),
        // The state after the last tick, not between the last two.
        alpha: 1.0,
        tick_hz: session.config().tick_hz,
    };
    let mut draw = painter.begin(width, height);
    draw.begin_ui_check();
    game.draw(&mut draw, &frame);
    let layout = draw
        .ui_error()
        .map(|message| Diagnostic::new(Code::UI_BOUNDS, format!("{}: {message}", path.display())));
    game.prepare(&mut context(&gpu, &mut painter, size), &frame);
    painter.prepare(&gpu);
    let image = target
        .render(&gpu, painter.clear_color(), |pass| {
            painter.render(pass);
            game.render(pass);
        })
        .map_err(|err| render_error("screenshot", &err))?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| {
            Diagnostic::new(
                Code::WRITE_FAILED,
                format!("could not create {}: {err}", parent.display()),
            )
        })?;
    }
    image
        .save_png(path)
        .map_err(|err| render_error(&format!("could not save {}", path.display()), &err))?;
    Ok((gpu.adapter_summary().name, layout))
}

fn context<'a>(gpu: &'a Gpu, painter: &'a mut Painter, size: (u32, u32)) -> Context<'a> {
    Context {
        gpu: Some(gpu),
        surface_format: OffscreenTarget::FORMAT,
        size,
        painter: Some(painter),
        sounds: None,
    }
}
