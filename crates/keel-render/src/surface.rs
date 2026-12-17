use crate::{Color, Gpu, RenderError};
#[cfg(not(target_arch = "wasm32"))]
use crate::{Image, readback::Readback};

/// How a window surface presents frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceOptions {
    /// Wait for the display's vertical sync. Off renders as fast as possible,
    /// which is useful for measuring frame cost.
    pub vsync: bool,
}

impl Default for SurfaceOptions {
    fn default() -> Self {
        Self { vsync: true }
    }
}

/// The swapchain of a window: where frames go to be shown.
pub struct WindowSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    can_capture: bool,
}

/// What happened to a frame passed to [`WindowSurface::render`].
#[derive(Debug)]
pub enum FrameOutcome {
    /// The frame was drawn and shown.
    Presented,
    /// The frame was drawn, shown and also read back.
    #[cfg(not(target_arch = "wasm32"))]
    Captured(Image),
    /// Nothing was drawn, e.g. the window is minimised or hidden, or the
    /// surface was reconfigured. Try again next frame.
    Skipped(SkipReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    ZeroSize,
    Occluded,
    Timeout,
    Reconfigured,
}

impl WindowSurface {
    pub(crate) fn new(
        gpu: &Gpu,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        options: SurfaceOptions,
    ) -> Result<Self, RenderError> {
        let caps = surface.get_capabilities(gpu.adapter());
        if caps.formats.is_empty() {
            return Err(RenderError::Surface(
                "the adapter cannot present to this window".into(),
            ));
        }
        // An sRGB format makes the GPU apply gamma, matching offscreen
        // targets, so the same pipeline looks the same in both.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::has_srgb_suffix)
            .unwrap_or(caps.formats[0]);
        let can_capture = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if can_capture {
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let present_mode = choose_present_mode(&caps.present_modes, options.vsync);
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            desired_maximum_frame_latency: 2,
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        let mut this = Self {
            surface,
            config,
            can_capture,
        };
        if width > 0 && height > 0 {
            this.configure(gpu);
        }
        Ok(this)
    }

    /// Format pipelines drawing to this surface must use.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Current size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// The present mode chosen for the `vsync` option.
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }

    /// Whether frames can be read back with `capture = true`.
    pub fn can_capture(&self) -> bool {
        self.can_capture
    }

    /// Call when the window is resized. A zero size (minimised) is
    /// remembered and frames are skipped until the window has an area again.
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        if width == 0 || height == 0 {
            self.config.width = 0;
            self.config.height = 0;
            return;
        }
        if (width, height) != self.size() {
            self.config.width = width;
            self.config.height = height;
            self.configure(gpu);
        }
    }

    fn configure(&mut self, gpu: &Gpu) {
        self.surface.configure(gpu.device(), &self.config);
    }

    /// Clears the next frame to `clear`, lets `draw` record into the render
    /// pass and presents it. With `capture`, the presented pixels are also
    /// read back (native only, needs [`WindowSurface::can_capture`]).
    pub fn render(
        &mut self,
        gpu: &Gpu,
        clear: Color,
        capture: bool,
        draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> Result<FrameOutcome, RenderError> {
        if self.config.width == 0 || self.config.height == 0 {
            return Ok(FrameOutcome::Skipped(SkipReason::ZeroSize));
        }
        if capture && !self.can_capture {
            return Err(RenderError::Readback(
                "this surface does not support COPY_SRC, so frames cannot be captured".into(),
            ));
        }

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Draw this one, rebuild the swapchain for the next.
                self.configure(gpu);
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.configure(gpu);
                return Ok(FrameOutcome::Skipped(SkipReason::Reconfigured));
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(FrameOutcome::Skipped(SkipReason::Occluded));
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(FrameOutcome::Skipped(SkipReason::Timeout));
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RenderError::Validation(
                    "acquiring the next surface texture failed validation".into(),
                ));
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        let scopes = crate::gpu::ErrorScopes::push(gpu.device());

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("keel window frame"),
            });
        crate::pass::clear_and_draw(&mut encoder, &view, clear, draw);

        #[cfg(not(target_arch = "wasm32"))]
        let readback = if capture {
            Some(Readback::record(
                gpu.device(),
                &mut encoder,
                &frame.texture,
            )?)
        } else {
            None
        };

        gpu.queue().submit([encoder.finish()]);
        gpu.queue().present(frame);

        #[cfg(not(target_arch = "wasm32"))]
        {
            scopes.pop()?;
            if let Some(readback) = readback {
                return Ok(FrameOutcome::Captured(readback.finish(gpu)?));
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = capture;

        Ok(FrameOutcome::Presented)
    }
}

/// Fifo (vsync) is supported everywhere. Without vsync, prefer Immediate,
/// then Mailbox (no tearing), and fall back to Fifo.
fn choose_present_mode(supported: &[wgpu::PresentMode], vsync: bool) -> wgpu::PresentMode {
    use wgpu::PresentMode as P;
    if !vsync {
        for mode in [P::Immediate, P::Mailbox] {
            if supported.contains(&mode) {
                return mode;
            }
        }
    }
    P::Fifo
}

#[cfg(test)]
mod tests {
    use super::choose_present_mode;
    use wgpu::PresentMode as P;

    #[test]
    fn vsync_is_always_fifo() {
        assert_eq!(choose_present_mode(&[P::Immediate, P::Fifo], true), P::Fifo);
    }

    #[test]
    fn no_vsync_prefers_immediate_then_mailbox() {
        assert_eq!(
            choose_present_mode(&[P::Fifo, P::Mailbox, P::Immediate], false),
            P::Immediate
        );
        assert_eq!(
            choose_present_mode(&[P::Fifo, P::Mailbox], false),
            P::Mailbox
        );
        assert_eq!(choose_present_mode(&[P::Fifo], false), P::Fifo);
    }
}
