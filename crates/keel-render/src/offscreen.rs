use crate::Gpu;
#[cfg(not(target_arch = "wasm32"))]
use crate::{Color, Image, RenderError, readback::Readback};

/// A texture to render into without a window, readable back as an [`Image`].
pub struct OffscreenTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl OffscreenTarget {
    /// sRGB RGBA8, the format every target supports and PNGs use.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Self {
        assert!(width > 0 && height > 0, "target size must be non-zero");
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("keel offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }

    pub fn width(&self) -> u32 {
        self.texture.width()
    }

    pub fn height(&self) -> u32 {
        self.texture.height()
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        Self::FORMAT
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Clears the target to `clear`, lets `draw` record commands into the
    /// render pass, then reads the result back.
    ///
    /// wgpu validation errors are returned as [`RenderError::Validation`]
    /// instead of panicking.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render(
        &self,
        gpu: &Gpu,
        clear: Color,
        draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> Result<Image, RenderError> {
        let scopes = crate::gpu::ErrorScopes::push(gpu.device());
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("keel offscreen frame"),
            });
        crate::pass::clear_and_draw(&mut encoder, &self.view, clear, draw);
        let readback = Readback::record(gpu.device(), &mut encoder, &self.texture)?;
        gpu.queue().submit([encoder.finish()]);
        scopes.pop()?;
        readback.finish(gpu)
    }

    /// Reads the current contents of the target back from the GPU.
    ///
    /// Native only for now: it blocks until the GPU is done, which the
    /// browser does not allow.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(&self, gpu: &Gpu) -> Result<Image, RenderError> {
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("keel offscreen readback"),
            });
        let readback = Readback::record(gpu.device(), &mut encoder, &self.texture)?;
        gpu.queue().submit([encoder.finish()]);
        readback.finish(gpu)
    }
}
