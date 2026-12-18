//! The drawing API for game code: [`Draw`] queues rectangles, circles,
//! sprites and text through a camera, [`Painter`] owns the GPU side and runs once per
//! frame. `keel-app` drives the painter, so games only see [`Draw`].

use std::fmt::{self, Display, Write as _};

use crate::{
    Camera2d, Color, Filter, Gpu, Image, RenderError, Sprite, SpriteBatch, TextureId, font,
};

/// Owns what [`Draw`] needs on the GPU: a [`SpriteBatch`], the built-in
/// font and the frame's background colour.
///
/// Every frame: [`begin`](Self::begin) a [`Draw`], queue the frame with it,
/// then [`prepare`](Self::prepare) outside the render pass and
/// [`render`](Self::render) inside it, cleared to
/// [`clear_color`](Self::clear_color). `render` only draws what `prepare`
/// uploaded, so it may run twice for the same frame.
pub struct Painter {
    batch: SpriteBatch,
    font: TextureId,
    size: [u32; 2],
    clear: Color,
}

impl Painter {
    /// Creates the pipeline for render targets of `format` and uploads the
    /// font.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let mut batch = SpriteBatch::new(gpu, format);
        let font = batch
            .add_texture(gpu, &font::atlas(), Filter::Nearest)
            .expect("the font atlas is far below every GPU's texture limit");
        Self {
            batch,
            font,
            size: [0, 0],
            clear: Color::BLACK,
        }
    }

    /// Uploads `image` for [`Sprite`]s drawn with this painter. See
    /// [`SpriteBatch::add_texture`].
    pub fn add_texture(
        &mut self,
        gpu: &Gpu,
        image: &Image,
        filter: Filter,
    ) -> Result<TextureId, RenderError> {
        self.batch.add_texture(gpu, image, filter)
    }

    /// Starts a frame for a `width` × `height` pixel target: forgets the
    /// last frame, its background colour and its camera.
    pub fn begin(&mut self, width: u32, height: u32) -> Draw<'_> {
        self.batch.clear();
        self.size = [width, height];
        self.clear = Color::BLACK;
        Draw {
            painter: self,
            window: [width as f32, height as f32],
            scale: 1.0,
            offset: [0.0, 0.0],
            #[cfg(not(target_arch = "wasm32"))]
            ui: None,
        }
    }

    /// The background colour set with [`Draw::clear`] this frame.
    pub fn clear_color(&self) -> Color {
        self.clear
    }

    /// Uploads the frame. Call after the [`Draw`] is done, outside the
    /// render pass.
    pub fn prepare(&mut self, gpu: &Gpu) {
        let [w, h] = self.size.map(|n| n.max(1));
        self.batch.prepare(gpu, &Camera2d::screen(w, h));
    }

    /// Records the draw calls for the frame uploaded by
    /// [`prepare`](Self::prepare).
    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.batch.draw(pass);
    }

    /// Quads queued this frame (each non-space character is one).
    pub fn len(&self) -> usize {
        self.batch.len()
    }

    pub fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    /// Draw calls this frame: one per run of consecutive quads with the same
    /// texture. Rectangles and text share the font texture.
    pub fn draw_calls(&self) -> usize {
        self.batch.draw_calls()
    }
}

/// One frame's drawing, in the order of the calls: later calls draw on top.
///
/// Positions and sizes are in world units seen through the current camera.
/// Every frame starts with one unit per window pixel, `(0, 0)` at the top
/// left and `y` pointing down; [`fit`](Self::fit) and
/// [`camera`](Self::camera) change it for what is drawn after them. A
/// camera always keeps the aspect ratio: the whole requested area is
/// visible, centred, and the window shows more on the sides that are left
/// over (see [`visible`](Self::visible)). Nothing is clipped.
pub struct Draw<'a> {
    painter: &'a mut Painter,
    window: [f32; 2],
    /// Window pixels per world unit, the same on both axes.
    scale: f32,
    /// Window pixel of the world origin.
    offset: [f32; 2],
    #[cfg(not(target_arch = "wasm32"))]
    ui: Option<Vec<UiBox>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct UiBox {
    name: String,
    min: [f32; 2],
    max: [f32; 2],
}

#[cfg(not(target_arch = "wasm32"))]
impl Draw<'_> {
    /// Start collecting UI bounds for this offscreen frame.
    pub fn begin_ui_check(&mut self) {
        self.ui = Some(Vec::new());
    }

    /// First layout violation in draw order, in window pixels. Allow a
    /// thousandth of a pixel for rounding at touching edges.
    pub fn ui_error(&self) -> Option<String> {
        const EPS: f32 = 0.001;
        let boxes = self.ui.as_ref()?;
        for (i, b) in boxes.iter().enumerate() {
            let UiBox { name, min, max } = b;
            if !(0..2).all(|k| min[k] >= -EPS && max[k] <= self.window[k] + EPS && min[k] < max[k])
            {
                return Some(format!(
                    "UI {name:?} {min:?}..{max:?} must have positive size and fit viewport {:?}",
                    self.window
                ));
            }
            for a in &boxes[..i] {
                if (0..2).all(|k| max[k].min(a.max[k]) - min[k].max(a.min[k]) > EPS) {
                    return Some(format!(
                        "UI {name:?} {min:?}..{max:?} overlaps {:?} {:?}..{:?}",
                        a.name, a.min, a.max
                    ));
                }
            }
        }
        None
    }
}

impl Draw<'_> {
    /// Mark a peer UI element for headless screenshot checks. Use its
    /// top-left and size in the current camera. Mark the element once, not
    /// its nested decorations. Does not draw or affect interactive frames.
    pub fn ui_bounds(&mut self, name: &str, position: [f32; 2], size: [f32; 2]) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let min = self.to_window(position);
            let Some(ui) = &mut self.ui else { return };
            let max = std::array::from_fn(|k| min[k] + size[k] * self.scale);
            ui.push(UiBox {
                name: name.to_owned(),
                min,
                max,
            });
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (name, position, size);
    }

    /// Sets the frame's background colour (default black). The frame starts
    /// with it whatever is drawn; the last call wins.
    pub fn clear(&mut self, color: Color) {
        self.painter.clear = color;
    }

    /// Shows the world area from `(0, 0)` to `area`, as large as fits,
    /// centred, for what is drawn after this call. Short for
    /// `camera(Camera2d::new([area[0] / 2.0, area[1] / 2.0], area))`.
    pub fn fit(&mut self, area: [f32; 2]) {
        self.camera(Camera2d::new([area[0] / 2.0, area[1] / 2.0], area));
    }

    /// Shows `camera.viewport / camera.zoom` world units around
    /// `camera.center`, as large as fits, for what is drawn after this call.
    /// Unlike [`SpriteBatch::prepare`], the viewport is never stretched to
    /// the window's aspect ratio; the window shows more instead.
    ///
    /// # Panics
    ///
    /// If the area is not positive and finite.
    pub fn camera(&mut self, camera: Camera2d) {
        let area = camera.viewport.map(|v| v / camera.zoom);
        assert!(
            area.iter().all(|v| v.is_finite() && *v > 0.0),
            "camera area must be positive and finite, got {area:?} (viewport / zoom)"
        );
        let [w, h] = self.window;
        self.scale = (w / area[0]).min(h / area[1]);
        self.offset = [
            w / 2.0 - camera.center[0] * self.scale,
            h / 2.0 - camera.center[1] * self.scale,
        ];
    }

    /// The world area the window shows with the current camera, as
    /// `(top_left, bottom_right)`. Anchor HUD items to it, e.g.
    /// `let (min, max) = d.visible();` and draw at `[max[0] - 40.0, min[1] + 4.0]`.
    pub fn visible(&self) -> ([f32; 2], [f32; 2]) {
        let world = |p: [f32; 2]| {
            [
                (p[0] - self.offset[0]) / self.scale,
                (p[1] - self.offset[1]) / self.scale,
            ]
        };
        (world([0.0, 0.0]), world(self.window))
    }

    /// A solid rectangle with its top left corner at `position`.
    pub fn rect(&mut self, position: [f32; 2], size: [f32; 2], color: Color) {
        let sprite = Sprite::new(self.painter.font, position, size)
            .with_uv(font::uv(font::WHITE))
            .with_color(color);
        self.sprite(sprite);
    }

    /// A solid circle of `radius` units around `center`. Its edge is
    /// smoothed over one window pixel. Nothing is drawn for a radius of 0
    /// or less.
    pub fn circle(&mut self, center: [f32; 2], radius: f32, color: Color) {
        self.ring(center, radius, radius, color);
    }

    /// A circle outline of `radius` units around `center`, `width` units
    /// thick, drawn inwards: the ring covers the distances `radius - width`
    /// to `radius`. A `width` of `radius` or more is a solid
    /// [`circle`](Self::circle). Edges are smoothed over one window pixel,
    /// so keep `width` at a window pixel or more. Nothing is drawn for a
    /// radius or width of 0 or less.
    ///
    /// A shrinking ring around a fixed one reads as a countdown without
    /// colour: `d.ring(at, 28.0, 1.0, red)` stays, and
    /// `d.ring(at, 28.0 + 40.0 * (1.0 - t), 2.0, red)` closes in as `t` goes
    /// from 0 to 1.
    pub fn ring(&mut self, center: [f32; 2], radius: f32, width: f32, color: Color) {
        if !(radius > 0.0 && width > 0.0) {
            return;
        }
        let size = [radius * 2.0; 2];
        let mut sprite = Sprite::new(self.painter.font, center, size)
            .with_pivot([0.5, 0.5])
            .with_uv(font::uv(font::WHITE))
            .with_color(color);
        sprite.position = self.to_window(sprite.position);
        sprite.size = sprite.size.map(|v| v * self.scale);
        let hole = (1.0 - width / radius).max(0.0);
        self.painter.batch.push_shape(&sprite, hole);
    }

    /// A textured quad; see [`Sprite`]. Textures come from
    /// `Context::add_texture` in `keel-app` (or [`Painter::add_texture`]).
    #[inline]
    pub fn sprite(&mut self, mut sprite: Sprite) {
        sprite.position = self.to_window(sprite.position);
        sprite.size = sprite.size.map(|v| v * self.scale);
        self.painter.batch.push(&sprite);
    }

    /// Draws `text` with its top left corner at `position`, each line
    /// `height` units tall, and returns the size it covers (the same as
    /// [`text_size`](Self::text_size)). `text` is anything printable:
    /// `"GAME OVER"`, `world.score`, `format_args!("LIVES {}", lives)`.
    ///
    /// The built-in 5×8 pixel font covers printable ASCII; other characters
    /// show as U+FFFD, a diamond with a question mark. `\n` starts a new line; there is
    /// no wrapping. Every character advances `height * 5 / 8`. Heights that
    /// are multiples of 8 window pixels (after the camera) look sharpest; the
    /// top left corner is rounded to a whole pixel, which does not change
    /// the returned size.
    pub fn text(
        &mut self,
        position: [f32; 2],
        text: impl Display,
        height: f32,
        color: Color,
    ) -> [f32; 2] {
        let pixel = height / font::CELL[1] as f32 * self.scale;
        let origin = self.to_window(position).map(f32::round);
        let mut layout = Layout::new(Some(Glyphs {
            batch: &mut self.painter.batch,
            font: self.painter.font,
            origin,
            cell: font::CELL.map(|n| n as f32 * pixel),
            color,
        }));
        layout.write(&text);
        layout.size(height)
    }

    /// The size [`text`](Self::text) would cover, without drawing.
    pub fn text_size(&self, text: impl Display, height: f32) -> [f32; 2] {
        let mut layout = Layout::new(None);
        layout.write(&text);
        layout.size(height)
    }

    #[inline]
    fn to_window(&self, p: [f32; 2]) -> [f32; 2] {
        [
            p[0] * self.scale + self.offset[0],
            p[1] * self.scale + self.offset[1],
        ]
    }
}

/// Lays text out in character cells; with `glyphs`, also queues them.
/// Writing through `fmt::Write` keeps `Display` values from allocating.
struct Layout<'a> {
    glyphs: Option<Glyphs<'a>>,
    column: u32,
    line: u32,
    columns: u32,
}

struct Glyphs<'a> {
    batch: &'a mut SpriteBatch,
    font: TextureId,
    /// Window pixel of the top left corner.
    origin: [f32; 2],
    /// Cell size in window pixels.
    cell: [f32; 2],
    color: Color,
}

impl<'a> Layout<'a> {
    fn new(glyphs: Option<Glyphs<'a>>) -> Self {
        Self {
            glyphs,
            column: 0,
            line: 0,
            columns: 0,
        }
    }

    fn write(&mut self, text: &impl Display) {
        // Only fails if the value's own `Display` does; show what it wrote.
        let _ = write!(self, "{text}");
    }

    fn size(&self, height: f32) -> [f32; 2] {
        let unit = height / font::CELL[1] as f32;
        [
            self.columns as f32 * font::CELL[0] as f32 * unit,
            (self.line + 1) as f32 * height,
        ]
    }
}

impl fmt::Write for Layout<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            if c == '\n' {
                self.line += 1;
                self.column = 0;
                continue;
            }
            if c != ' '
                && let Some(g) = &mut self.glyphs
            {
                let position = [
                    g.origin[0] + self.column as f32 * g.cell[0],
                    g.origin[1] + self.line as f32 * g.cell[1],
                ];
                g.batch.push(
                    &Sprite::new(g.font, position, g.cell)
                        .with_uv(font::uv(font::glyph(c)))
                        .with_color(g.color),
                );
            }
            self.column += 1;
            self.columns = self.columns.max(self.column);
        }
        Ok(())
    }
}

/// Which of `count` animation frames to show `ticks` ticks after the
/// animation started, each frame lasting `ticks_per_frame` ticks, looping.
/// A pure function of its arguments, so replays and repeated draws of the
/// same tick show the same frame: `frame_at(frame.tick, 6, 4)` is 0 for
/// ticks 0–5, 1 for 6–11, …, and 0 again from 24. Pass the ticks since an
/// event (`frame.tick - attack_started`) to start from frame 0 there.
///
/// `ticks_per_frame` 0 counts as 1; `count` 0 gives 0.
pub fn frame_at(ticks: u64, ticks_per_frame: u64, count: u32) -> u32 {
    if count == 0 {
        return 0;
    }
    let frame = ticks / ticks_per_frame.max(1) % u64::from(count);
    u32::try_from(frame).expect("less than count")
}

#[cfg(test)]
mod tests {
    use super::frame_at;

    #[test]
    fn frame_at_steps_and_loops() {
        let frames: Vec<u32> = (0..30).map(|t| frame_at(t, 6, 4)).collect();
        assert_eq!(&frames[..6], &[0; 6]);
        assert_eq!(&frames[6..12], &[1; 6]);
        assert_eq!(&frames[18..24], &[3; 6]);
        assert_eq!(&frames[24..], &[0; 6]);
    }

    #[test]
    fn frame_at_has_defined_edge_cases() {
        assert_eq!(frame_at(5, 0, 4), 1, "0 ticks per frame counts as 1");
        assert_eq!(frame_at(5, 6, 0), 0, "no frames");
        assert_eq!(frame_at(u64::MAX, 1, 3), (u64::MAX % 3) as u32);
    }
}
