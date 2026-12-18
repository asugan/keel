//! Instanced sprite rendering: one quad per sprite, one draw call per run of
//! consecutive sprites that share a texture.

use crate::{Camera2d, Color, Gpu, Image, RenderError};

/// A texture owned by a [`SpriteBatch`], returned by
/// [`SpriteBatch::add_texture`]. Only valid for the batch that created it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextureId {
    index: u32,
    // Texture limits stay far below u16::MAX (16384 on desktop GPUs), and a
    // smaller id keeps `Sprite` and run checks small.
    width: u16,
    height: u16,
}

impl TextureId {
    /// Width and height in pixels.
    pub fn size(self) -> [u32; 2] {
        [self.width.into(), self.height.into()]
    }

    /// An id for a texture of this size that no batch holds, for checking a
    /// game's loading without a GPU (`keel_app::check_view`). Drawing it is
    /// a bug. `None` if a side is 0 or above 65535.
    #[doc(hidden)]
    pub fn unloaded(width: u32, height: u32) -> Option<Self> {
        let (Ok(width), Ok(height)) = (u16::try_from(width), u16::try_from(height)) else {
            return None;
        };
        (width > 0 && height > 0).then_some(Self {
            index: u32::MAX,
            width,
            height,
        })
    }
}

/// How a texture is sampled when it is drawn larger or smaller than its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Sharp texels; the right choice for pixel art.
    #[default]
    Nearest,
    /// Smooth interpolation between texels.
    Linear,
}

/// One textured, tinted, rotated quad.
///
/// World coordinates have `y` pointing down (see [`Camera2d`]), so positive
/// rotation turns clockwise on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub texture: TextureId,
    /// World position of the pivot.
    pub position: [f32; 2],
    /// Size in world units.
    pub size: [f32; 2],
    /// Point the sprite is placed and rotated around, as a fraction of its
    /// size: `[0, 0]` is the top left corner, `[0.5, 0.5]` the centre.
    pub pivot: [f32; 2],
    /// Rotation in radians around the pivot.
    pub rotation: f32,
    /// Texture area to show as `[u0, v0, u1, v1]` in `0..1`, `(0, 0)` at
    /// the top left of the texture; `u0 > u1` mirrors. Usually set with
    /// [`Sprite::with_region`] in pixels.
    pub uv: [f32; 4],
    /// Multiplied with the texture. Straight (not premultiplied) alpha.
    pub color: Color,
}

impl Sprite {
    /// The whole texture, untinted, with its top left corner at `position`.
    pub fn new(texture: TextureId, position: [f32; 2], size: [f32; 2]) -> Self {
        Self {
            texture,
            position,
            size,
            pivot: [0.0, 0.0],
            rotation: 0.0,
            uv: [0.0, 0.0, 1.0, 1.0],
            color: Color::WHITE,
        }
    }

    pub fn with_pivot(mut self, pivot: [f32; 2]) -> Self {
        self.pivot = pivot;
        self
    }

    pub fn with_rotation(mut self, radians: f32) -> Self {
        self.rotation = radians;
        self
    }

    pub fn with_uv(mut self, uv: [f32; 4]) -> Self {
        self.uv = uv;
        self
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Shows only the pixel area `x, y, width, height` of the texture, e.g.
    /// one frame of a sprite sheet (`(0, 0)` is its top left pixel). Keeps
    /// the mirroring set by [`flip_x`](Self::flip_x) and
    /// [`flip_y`](Self::flip_y), before or after.
    pub fn with_region(self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let [tw, th] = self.texture.size().map(|n| n as f32);
        let (fx, fy) = (self.uv[0] > self.uv[2], self.uv[1] > self.uv[3]);
        let uv = [
            x as f32 / tw,
            y as f32 / th,
            (x + width) as f32 / tw,
            (y + height) as f32 / th,
        ];
        self.with_uv(uv).flip_x(fx).flip_y(fy)
    }

    /// Mirrors the sprite left to right when `mirrored` is true, e.g.
    /// `.flip_x(facing_left)`. Sets the mirroring; calling it twice does not
    /// undo it.
    pub fn flip_x(mut self, mirrored: bool) -> Self {
        if (self.uv[0] > self.uv[2]) != mirrored {
            self.uv.swap(0, 2);
        }
        self
    }

    /// Mirrors the sprite top to bottom when `mirrored` is true.
    pub fn flip_y(mut self, mirrored: bool) -> Self {
        if (self.uv[1] > self.uv[3]) != mirrored {
            self.uv.swap(1, 3);
        }
        self
    }
}

/// Floats per instance: position 2, size 2, pivot 2, rotation (cos, sin) 2,
/// uv 4, premultiplied colour 4, shape 1 (see [`SpriteBatch::push_shape`]).
const INSTANCE_FLOATS: usize = 17;
type Instance = [f32; INSTANCE_FLOATS];
const INSTANCE_BYTES: u64 = (INSTANCE_FLOATS * 4) as u64;

/// Sprites to draw this frame, in order, with the GPU resources to draw them.
///
/// Every frame: [`clear`](Self::clear), [`push`](Self::push) sprites
/// back to front, [`prepare`](Self::prepare) with the camera, then
/// [`draw`](Self::draw) inside the render pass. Sprites are drawn in the
/// order they were pushed; consecutive sprites with the same texture share
/// one instanced draw call, so group sprites by texture (or use an atlas)
/// where the order allows it.
///
/// Textures are stored with premultiplied alpha and blended accordingly,
/// so linear filtering does not darken transparent edges.
pub struct SpriteBatch {
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    samplers: [wgpu::Sampler; 2],
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    textures: Vec<TextureEntry>,
    white: TextureId,
    instances: Vec<Instance>,
    runs: Vec<Run>,
    buffer: Option<wgpu::Buffer>,
    /// Instances [`SpriteBatch::prepare`] uploaded; what `draw` will draw.
    prepared: usize,
}

struct TextureEntry {
    bind_group: wgpu::BindGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    texture: TextureId,
    start: u32,
    count: u32,
}

const SHADER: &str = r#"
struct Camera {
    // xy: world-to-NDC scale, zw: offset.
    transform: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var sprite_texture: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;

struct Instance {
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) pivot: vec2<f32>,
    @location(3) rotation: vec2<f32>,
    @location(4) uv: vec4<f32>,
    @location(5) color: vec4<f32>,
    // Below 0: the whole quad. From 0: an ellipse filling the quad, with a
    // hole of this fraction of its size (0 for none).
    @location(6) shape: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    // The corner, 0..1 across the quad.
    @location(2) local: vec2<f32>,
    @location(3) @interpolate(flat) shape: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32, sprite: Instance) -> VertexOutput {
    // Triangle strip corners: (0,0) (1,0) (0,1) (1,1).
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let local = (corner - sprite.pivot) * sprite.size;
    let c = sprite.rotation.x;
    let s = sprite.rotation.y;
    let world = sprite.position + vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);

    var out: VertexOutput;
    out.position = vec4<f32>(world * camera.transform.xy + camera.transform.zw, 0.0, 1.0);
    out.uv = mix(sprite.uv.xy, sprite.uv.zw, corner);
    out.color = sprite.color;
    out.local = corner;
    out.shape = sprite.shape;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Distance from the centre, 1 on the ellipse's edge. Edges fade over
    // one window pixel. Derivatives need uniform control flow, so this
    // runs for every quad and `select` picks the result.
    let d = length(in.local * 2.0 - 1.0);
    let pixel = max(fwidth(d), 1e-4);
    let outside = clamp((1.0 - d) / pixel + 0.5, 0.0, 1.0);
    let hole = select(clamp((d - in.shape) / pixel + 0.5, 0.0, 1.0), 1.0, in.shape <= 0.0);
    let coverage = select(1.0, outside * hole, in.shape >= 0.0);
    return textureSample(sprite_texture, sprite_sampler, in.uv) * in.color * coverage;
}
"#;

impl SpriteBatch {
    /// Creates the pipeline for render targets of `format`.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = gpu.device();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keel sprites"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keel sprite camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keel sprite texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keel sprite camera"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keel sprite camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keel sprites"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Float32x2,
            2 => Float32x2,
            3 => Float32x2,
            4 => Float32x4,
            5 => Float32x4,
            6 => Float32,
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keel sprites"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("keel sprite sampler"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        let samplers = [
            sampler(wgpu::FilterMode::Nearest),
            sampler(wgpu::FilterMode::Linear),
        ];

        let mut batch = Self {
            pipeline,
            texture_layout,
            samplers,
            camera_buffer,
            camera_bind_group,
            textures: Vec::new(),
            white: TextureId {
                index: 0,
                width: 1,
                height: 1,
            },
            instances: Vec::new(),
            runs: Vec::new(),
            buffer: None,
            prepared: 0,
        };
        batch.white = batch
            .add_texture(gpu, &Image::from_rgba8(1, 1, vec![255; 4]), Filter::Nearest)
            .expect("a 1x1 texture always fits");
        batch
    }

    /// Uploads `image` and returns its id. Pixels are premultiplied by alpha
    /// on the way.
    ///
    /// Fails if the image is larger than the GPU allows
    /// (`max_texture_dimension_2d`, at least 2048 everywhere).
    pub fn add_texture(
        &mut self,
        gpu: &Gpu,
        image: &Image,
        filter: Filter,
    ) -> Result<TextureId, RenderError> {
        let (width, height) = (image.width(), image.height());
        let max = gpu.device().limits().max_texture_dimension_2d;
        if width > max || height > max {
            return Err(RenderError::Texture(format!(
                "{width}x{height} is larger than this GPU's {max}x{max} limit; \
                 split the image into several textures"
            )));
        }
        if width == 0 || height == 0 {
            return Err(RenderError::Texture("image has no pixels".into()));
        }
        let (Ok(w16), Ok(h16)) = (u16::try_from(width), u16::try_from(height)) else {
            return Err(RenderError::Texture(format!(
                "{width}x{height} is larger than 65535 pixels on a side"
            )));
        };
        let id = TextureId {
            index: u32::try_from(self.textures.len()).expect("fewer than 4 billion textures"),
            width: w16,
            height: h16,
        };

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("keel sprite texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &premultiply(image.pixels()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = match filter {
            Filter::Nearest => &self.samplers[0],
            Filter::Linear => &self.samplers[1],
        };
        let bind_group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keel sprite texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        self.textures.push(TextureEntry { bind_group });
        Ok(id)
    }

    /// A 1×1 white texture, for solid rectangles. See [`SpriteBatch::rect`].
    pub fn white(&self) -> TextureId {
        self.white
    }

    /// Size of a texture in pixels.
    pub fn texture_size(&self, texture: TextureId) -> (u32, u32) {
        let [width, height] = texture.size();
        (width, height)
    }

    /// UV rectangle for the pixel area `x, y, width, height` of a texture,
    /// e.g. one frame of a sprite sheet. Use with [`Sprite::with_uv`].
    pub fn uv_rect(&self, texture: TextureId, x: u32, y: u32, width: u32, height: u32) -> [f32; 4] {
        let (tw, th) = self.texture_size(texture);
        let (tw, th) = (tw as f32, th as f32);
        [
            x as f32 / tw,
            y as f32 / th,
            (x + width) as f32 / tw,
            (y + height) as f32 / th,
        ]
    }

    /// Removes all queued sprites. Call at the start of every frame.
    pub fn clear(&mut self) {
        self.instances.clear();
        self.runs.clear();
    }

    /// Queues a sprite on top of those pushed before.
    #[inline]
    pub fn push(&mut self, sprite: &Sprite) {
        self.push_shape(sprite, -1.0);
    }

    /// Queues an ellipse that fills `sprite`'s quad, with edges smoothed
    /// over one window pixel. `hole` is the size of the hole in the middle
    /// as a fraction of the quad's size: 0 for a solid ellipse, 0.9 for a
    /// thin ring. Below 0 it is a plain [`push`](Self::push).
    #[inline]
    pub fn push_shape(&mut self, sprite: &Sprite, hole: f32) {
        assert!(
            (sprite.texture.index as usize) < self.textures.len(),
            "{:?} does not belong to this SpriteBatch",
            sprite.texture
        );
        let index = u32::try_from(self.instances.len()).expect("fewer than 4 billion sprites");
        match self.runs.last_mut() {
            Some(run) if run.texture == sprite.texture => run.count += 1,
            _ => self.runs.push(Run {
                texture: sprite.texture,
                start: index,
                count: 1,
            }),
        }

        let (sin, cos) = if sprite.rotation == 0.0 {
            (0.0, 1.0)
        } else {
            sprite.rotation.sin_cos()
        };
        let Color { r, g, b, a } = sprite.color;
        let [u0, v0, u1, v1] = sprite.uv;
        self.instances.push([
            sprite.position[0],
            sprite.position[1],
            sprite.size[0],
            sprite.size[1],
            sprite.pivot[0],
            sprite.pivot[1],
            cos,
            sin,
            u0,
            v0,
            u1,
            v1,
            r * a,
            g * a,
            b * a,
            a,
            hole,
        ]);
    }

    /// Queues a solid rectangle with its top left corner at `position`.
    pub fn rect(&mut self, position: [f32; 2], size: [f32; 2], color: Color) {
        self.push(&Sprite::new(self.white, position, size).with_color(color));
    }

    /// Number of queued sprites.
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// Draw calls [`SpriteBatch::draw`] will issue for the queued sprites.
    pub fn draw_calls(&self) -> usize {
        self.runs.len()
    }

    /// Uploads the queued sprites and the camera. Call after the last
    /// [`push`](Self::push) and before the render pass that draws them.
    ///
    /// One camera per batch and frame: preparing twice before submitting
    /// overwrites the first camera.
    pub fn prepare(&mut self, gpu: &Gpu, camera: &Camera2d) {
        gpu.queue().write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&camera.uniform()),
        );
        self.prepared = self.instances.len();
        if self.instances.is_empty() {
            return;
        }
        let needed = self.instances.len() as u64 * INSTANCE_BYTES;
        if self.buffer.as_ref().is_none_or(|b| b.size() < needed) {
            let max = gpu.device().limits().max_buffer_size;
            let size = needed
                .next_power_of_two()
                .max(256 * INSTANCE_BYTES)
                .min(max);
            self.buffer = Some(gpu.device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("keel sprite instances"),
                size: size.max(needed),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let buffer = self.buffer.as_ref().expect("allocated above");
        gpu.queue()
            .write_buffer(buffer, 0, bytemuck::cast_slice(&self.instances));
    }

    /// Records the draw calls for the sprites uploaded by the last
    /// [`prepare`](Self::prepare).
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(buffer) = self.buffer.as_ref().filter(|_| self.prepared > 0) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        let mut bound = None;
        for run in &self.runs {
            if run.start as usize >= self.prepared {
                break;
            }
            let count = run.count.min(self.prepared as u32 - run.start);
            if bound != Some(run.texture) {
                pass.set_bind_group(
                    1,
                    &self.textures[run.texture.index as usize].bind_group,
                    &[],
                );
                bound = Some(run.texture);
            }
            // Offsetting the buffer instead of using `first_instance` keeps
            // this working on WebGL2, which has no base instance.
            let start = u64::from(run.start) * INSTANCE_BYTES;
            let end = start + u64::from(count) * INSTANCE_BYTES;
            pass.set_vertex_buffer(0, buffer.slice(start..end));
            pass.draw(0..4, 0..count);
        }
    }
}

/// Multiplies colour by alpha in linear space and stores the result as sRGB
/// again, matching the `Rgba8UnormSrgb` texture format.
fn premultiply(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        match px[3] {
            255 => {}
            0 => *px = [0; 4],
            a => {
                let a = f32::from(a) / 255.0;
                for c in &mut px[..3] {
                    *c = crate::color::linear_to_srgb(crate::color::srgb_to_linear(*c) * a);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Sprite {
        let texture = TextureId {
            index: 0,
            width: 64,
            height: 16,
        };
        Sprite::new(texture, [0.0, 0.0], [16.0, 16.0])
    }

    #[test]
    fn region_is_in_pixels_and_keeps_the_mirroring() {
        let frame = sheet().with_region(16, 0, 16, 16);
        assert_eq!(frame.uv, [0.25, 0.0, 0.5, 1.0]);
        let mirrored = [0.5, 0.0, 0.25, 1.0];
        assert_eq!(frame.flip_x(true).uv, mirrored);
        assert_eq!(sheet().flip_x(true).with_region(16, 0, 16, 16).uv, mirrored);
        assert_eq!(frame.flip_y(true).uv, [0.25, 1.0, 0.5, 0.0]);
    }

    #[test]
    fn flip_sets_the_mirroring_instead_of_toggling() {
        let frame = sheet().with_region(16, 0, 16, 16);
        assert_eq!(frame.flip_x(true).flip_x(true).uv, frame.flip_x(true).uv);
        assert_eq!(frame.flip_x(true).flip_x(false).uv, frame.uv);
        assert_eq!(frame.flip_x(false).uv, frame.uv);
    }

    #[test]
    fn premultiply_keeps_opaque_and_clears_transparent() {
        let out = premultiply(&[10, 20, 30, 255, 200, 100, 50, 0]);
        assert_eq!(out, [10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn premultiply_halves_linear_intensity() {
        // White at alpha 128 becomes linear 0.502, which is sRGB 188.
        assert_eq!(premultiply(&[255, 255, 255, 128]), [188, 188, 188, 128]);
    }
}
