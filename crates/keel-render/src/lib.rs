//! GPU rendering for the Keel engine, built on [`wgpu`].
//!
//! The first building block is offscreen rendering: draw into a texture and
//! read it back as an [`Image`], so every visual feature can be checked
//! headlessly by saving a PNG or asserting on pixels.
//!
//! ```no_run
//! use keel_render::{Color, Gpu, OffscreenTarget, debug::TrianglePipeline};
//!
//! let gpu = Gpu::new_blocking()?;
//! let target = OffscreenTarget::new(&gpu, 256, 256);
//! let triangle = TrianglePipeline::new(&gpu, target.format());
//! let image = target.render(&gpu, Color::BLACK, |pass| triangle.draw(pass))?;
//! image.save_png("triangle.png")?;
//! # Ok::<(), keel_render::RenderError>(())
//! ```
//!
//! 2D games draw with [`SpriteBatch`]: textured, tinted, rotated quads in
//! one instanced draw call per texture, seen through a [`Camera2d`].
//!
//! For windows, [`Gpu::with_window`] creates the GPU together with a
//! [`WindowSurface`]; the `keel-app` crate does this for you.
//!
//! Adapter selection follows the standard wgpu environment variables:
//! `WGPU_BACKEND` (e.g. `vulkan`, `gl`), `WGPU_ADAPTER_NAME` (substring, e.g.
//! `llvmpipe` for the software Vulkan driver) and `WGPU_POWER_PREF`.

mod camera;
mod color;
pub mod debug;
mod error;
mod gpu;
mod image;
mod offscreen;
mod pass;
#[cfg(not(target_arch = "wasm32"))]
mod readback;
mod sprite;
mod surface;

pub use camera::Camera2d;
pub use color::Color;
pub use error::RenderError;
pub use gpu::{AdapterSummary, Gpu};
pub use image::Image;
pub use offscreen::OffscreenTarget;
pub use sprite::{Filter, Sprite, SpriteBatch, TextureId};
pub use surface::{FrameOutcome, SkipReason, SurfaceOptions, WindowSurface};

/// Re-exported so games and tools can write custom passes against the same
/// wgpu version Keel uses.
pub use wgpu;
