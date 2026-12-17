//! Sprite sheets with named clips: a PNG plus Aseprite-style JSON, embedded
//! with [`sheet!`](crate::sheet!), loaded with [`Context::add_sheet`] and
//! drawn with [`Clip::sprite`].

use std::sync::Arc;

use keel_core::sheet::{SheetData, SheetFrame, frame_at_ms};
use keel_core::{Code, Diagnostic};
use keel_render::{Image, Sprite, TextureId};

#[cfg(doc)]
use crate::Context;

/// A sprite sheet's two files, embedded in the game: made by
/// [`sheet!`](crate::sheet!).
#[derive(Clone, Copy, Debug)]
pub struct SheetFile {
    /// The files' stem: `mage` for `mage.png` and `mage.json`.
    pub name: &'static str,
    /// Their directory relative to the package, for messages.
    pub dir: &'static str,
    pub png: &'static [u8],
    pub json: &'static str,
}

/// Embeds the sprite sheet `NAME.png` + `NAME.json` from the package's
/// `assets/sprites/` (or the directory given second) as a [`SheetFile`],
/// for [`Context::add_sheet`]:
///
/// ```ignore
/// let mage = ctx.add_sheet(keel_app::sheet!("mage"))?;          // assets/sprites/mage.*
/// let bat = ctx.add_sheet(keel_app::sheet!("bat", "art/out"))?; // art/out/bat.*
/// ```
///
/// A missing file is a compile error.
#[macro_export]
macro_rules! sheet {
    ($name:literal) => {
        $crate::sheet!($name, "assets/sprites")
    };
    ($name:literal, $dir:literal) => {
        $crate::SheetFile {
            name: $name,
            dir: $dir,
            png: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/",
                $dir,
                "/",
                $name,
                ".png"
            )),
            json: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/",
                $dir,
                "/",
                $name,
                ".json"
            )),
        }
    };
}

impl SheetFile {
    /// `dir/name.png`.
    pub fn png_path(&self) -> String {
        format!("{}/{}.png", self.dir, self.name)
    }

    /// `dir/name.json`.
    pub fn json_path(&self) -> String {
        format!("{}/{}.json", self.dir, self.name)
    }

    /// Decodes the image and reads and checks the metadata, without a GPU.
    /// Failures are [`Code::BAD_ASSET`] naming the file and line (see
    /// [`SheetData::parse`]).
    pub fn load(&self) -> Result<(Image, SheetData), Diagnostic> {
        let image = Image::decode_png(self.png).map_err(|err| {
            Diagnostic::new(Code::BAD_ASSET, format!("{}: {err}", self.png_path()))
        })?;
        let data = SheetData::parse(
            self.name,
            &self.json_path(),
            self.json,
            [image.width(), image.height()],
        )?;
        Ok((image, data))
    }
}

/// A loaded sprite sheet: its texture plus frames and clips. Cheap to clone.
/// Look clips up once, in `Game::new`, with [`clip`](Self::clip).
#[derive(Clone, Debug)]
pub struct Sheet {
    texture: TextureId,
    data: Arc<SheetData>,
}

impl Sheet {
    /// A sheet for `data` whose image is uploaded as `texture`. Games use
    /// [`Context::add_sheet`], which does both.
    pub fn from_parts(texture: TextureId, data: SheetData) -> Self {
        Self {
            texture,
            data: Arc::new(data),
        }
    }

    /// The files' stem, e.g. `mage`.
    pub fn name(&self) -> &str {
        self.data.name()
    }

    pub fn texture(&self) -> TextureId {
        self.texture
    }

    /// Frames, clips and the image size, as read from the JSON.
    pub fn data(&self) -> &SheetData {
        &self.data
    }

    /// The clip (frame tag) called `name`. An unknown name is
    /// [`Code::UNKNOWN_ASSET`]: the message names the file, suggests the
    /// closest clip and lists them all.
    pub fn clip(&self, name: &str) -> Result<Clip, Diagnostic> {
        let range = self.data.clip(name)?;
        Ok(Clip {
            texture: self.texture,
            frames: self.data.frames()[range.frames.clone()].into(),
            first: range.frames.start,
        })
    }

    /// Frame `index` of the sheet (in file order) centred on `position`,
    /// one world unit per pixel. See [`Clip::sprite`].
    ///
    /// # Panics
    ///
    /// If the sheet has no frame `index`.
    pub fn sprite(&self, index: usize, position: [f32; 2]) -> Sprite {
        frame_sprite(self.texture, &self.data.frames()[index], position)
    }
}

/// A named run of a sheet's frames, played forward at their own durations
/// and looped. Cheap to clone; look it up once with [`Sheet::clip`].
#[derive(Clone, Debug)]
pub struct Clip {
    texture: TextureId,
    frames: Arc<[SheetFrame]>,
    first: usize,
}

impl Clip {
    /// Frames in the clip (at least 1).
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Never true: clips have at least one frame.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// One loop, in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.frames.iter().map(|f| u64::from(f.duration_ms)).sum()
    }

    /// Which of the clip's frames (from 0) shows `ms` milliseconds after it
    /// started, looping.
    pub fn frame_at(&self, ms: u64) -> usize {
        frame_at_ms(&self.frames, ms)
    }

    /// The same frame as an index into the whole sheet.
    pub fn sheet_frame_at(&self, ms: u64) -> usize {
        self.first + self.frame_at(ms)
    }

    /// The frame showing `ms` milliseconds after the clip started, centred
    /// on `position` and one world unit per pixel. Pass simulation time:
    /// `frame.ms()` for an endless loop, `frame.ms_since(world.started)` to
    /// start from the first frame at a tick. Change it like any [`Sprite`]:
    /// `.flip_x(facing_left)` mirrors it in place, `.with_pivot([0.5, 1.0])`
    /// puts the bottom centre at `position`.
    pub fn sprite(&self, ms: u64, position: [f32; 2]) -> Sprite {
        frame_sprite(self.texture, &self.frames[self.frame_at(ms)], position)
    }
}

fn frame_sprite(texture: TextureId, f: &SheetFrame, position: [f32; 2]) -> Sprite {
    Sprite::new(texture, position, [f.width as f32, f.height as f32])
        .with_pivot([0.5, 0.5])
        .with_region(f.x, f.y, f.width, f.height)
}
