//! Sprite sheet metadata: frame rectangles, durations and named clips, read
//! from Aseprite's JSON Array export (or anything that writes the same
//! fields) and validated before a game plays.
//!
//! A sheet is a pair: `NAME.png` and `NAME.json`. The JSON's
//! `frames[].frame` (`x`, `y`, `w`, `h`, pixels from the top left) and
//! `frames[].duration` (milliseconds) describe the frames in order;
//! `meta.frameTags[]` (`name`, `from`, `to`, both inclusive) names clips;
//! `meta.image` names the PNG and `meta.size` its size. Every problem is a
//! [`Code::BAD_ASSET`] naming the file, line and field. Asking for a
//! clip the sheet does not have is [`Code::UNKNOWN_ASSET`] with the closest
//! name and the list of clips.
//!
//! Animation time is simulation time in whole milliseconds, so drawing the
//! same tick twice shows the same frame: see [`frame_at_ms`].

use std::ops::Range;

use crate::diag::{Code, Diagnostic, did_you_mean, suggest};
use crate::json::{self, Json, Kind};

/// The largest sheet, in pixels on each side, that every GPU and browser
/// (WebGL2) loads.
pub const MAX_SHEET_SIZE: u32 = 2048;

/// One frame: a pixel rectangle of the sheet and how long it shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SheetFrame {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Milliseconds, at least 1.
    pub duration_ms: u32,
}

/// A named run of frames, played forward and looped.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClipRange {
    pub name: String,
    /// Indices into [`SheetData::frames`]; never empty.
    pub frames: Range<usize>,
}

/// A validated sprite sheet's metadata (the image itself is decoded
/// elsewhere).
#[derive(Clone, PartialEq, Debug)]
pub struct SheetData {
    name: String,
    path: String,
    size: [u32; 2],
    frames: Vec<SheetFrame>,
    clips: Vec<ClipRange>,
}

impl SheetData {
    /// Reads and checks the metadata of sheet `name` from `json` (read from
    /// `json_path`, for messages), for an image of `image_size` pixels.
    ///
    /// Refused, with the line and field: JSON that does not parse, a
    /// `frames` object (Aseprite's Hash layout) instead of an array, no
    /// frames, empty or out-of-bounds rectangles, rotated or trimmed frames,
    /// missing or zero durations, a `meta.image` other than `NAME.png`, a
    /// `meta.size` other than the image's, clips without a name, with a
    /// name used twice, with a range outside the frames or backwards, or
    /// played other than `forward` or with a repeat count, and images larger
    /// than [`MAX_SHEET_SIZE`].
    pub fn parse(
        name: &str,
        json_path: &str,
        json: &str,
        image_size: [u32; 2],
    ) -> Result<Self, Diagnostic> {
        let bad = |line: Option<usize>, message: String| {
            let at = line.map_or_else(String::new, |l| format!(":{l}"));
            Diagnostic::new(Code::BAD_ASSET, format!("{json_path}{at}: {message}"))
        };
        let [w, h] = image_size;
        if w > MAX_SHEET_SIZE || h > MAX_SHEET_SIZE {
            let png = sibling_png(json_path);
            return Err(Diagnostic::new(
                Code::BAD_ASSET,
                format!(
                    "{png}: {w}x{h} is larger than {MAX_SHEET_SIZE}x{MAX_SHEET_SIZE}, the largest \
                     sheet every GPU loads; split it into several sheets"
                ),
            ));
        }
        let root = json::parse(json).map_err(|err| bad(Some(err.line), err.message))?;
        let fail = |value: &Json, message: String| bad(Some(value.line), message);
        if !matches!(root.kind, Kind::Object(_)) {
            return Err(fail(
                &root,
                format!("expected an object, found {}", root.describe()),
            ));
        }

        let frames = match root.get("frames") {
            None => return Err(bad(None, "no \"frames\"".into())),
            Some(Json {
                kind: Kind::Array(items),
                ..
            }) => items,
            Some(
                v @ Json {
                    kind: Kind::Object(_),
                    ..
                },
            ) => {
                return Err(fail(
                    v,
                    "\"frames\" is an object (Aseprite's \"Hash\" layout); export the \
                     metadata as \"Array\""
                        .into(),
                ));
            }
            Some(v) => {
                return Err(fail(
                    v,
                    format!("\"frames\" must be an array, found {}", v.describe()),
                ));
            }
        };
        if frames.is_empty() {
            return Err(fail(&root, "\"frames\" is empty".into()));
        }
        let frames = frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                read_frame(f, &format!("frames[{i}]"), image_size).map_err(|(l, m)| bad(Some(l), m))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let meta = match root.get("meta") {
            None => return Err(bad(None, "no \"meta\"".into())),
            Some(m) if !matches!(m.kind, Kind::Object(_)) => {
                return Err(fail(
                    m,
                    format!("\"meta\" must be an object, found {}", m.describe()),
                ));
            }
            Some(m) => m,
        };
        let expected = format!("{name}.png");
        match meta.get("image") {
            Some(Json {
                kind: Kind::String(image),
                ..
            }) if file_name(image) == expected => {}
            Some(
                v @ Json {
                    kind: Kind::String(image),
                    ..
                },
            ) => {
                return Err(fail(
                    v,
                    format!("meta.image is {image:?}, expected the sheet's own image {expected:?}"),
                ));
            }
            Some(v) => {
                return Err(fail(
                    v,
                    format!("meta.image must be a string, found {}", v.describe()),
                ));
            }
            None => return Err(fail(meta, format!("no meta.image (expected {expected:?})"))),
        }
        match meta.get("size") {
            Some(size) => {
                let dw = field_u32(size, "w", "meta.size").map_err(|(l, m)| bad(Some(l), m))?;
                let dh = field_u32(size, "h", "meta.size").map_err(|(l, m)| bad(Some(l), m))?;
                if [dw, dh] != image_size {
                    return Err(fail(
                        size,
                        format!(
                            "meta.size is {dw}x{dh} but {} is {w}x{h}; export the image and the \
                             metadata together",
                            sibling_png(json_path)
                        ),
                    ));
                }
            }
            None => return Err(fail(meta, "no meta.size".into())),
        }

        let mut clips: Vec<ClipRange> = Vec::new();
        match meta.get("frameTags") {
            None => {}
            Some(Json {
                kind: Kind::Array(tags),
                ..
            }) => {
                for (i, tag) in tags.iter().enumerate() {
                    let clip = read_tag(tag, &format!("meta.frameTags[{i}]"), frames.len())
                        .map_err(|(l, m)| bad(Some(l), m))?;
                    if clips.iter().any(|c| c.name == clip.name) {
                        return Err(fail(
                            tag,
                            format!("meta.frameTags[{i}]: a second clip named {:?}", clip.name),
                        ));
                    }
                    clips.push(clip);
                }
            }
            Some(v) => {
                return Err(fail(
                    v,
                    format!("meta.frameTags must be an array, found {}", v.describe()),
                ));
            }
        }

        Ok(Self {
            name: name.into(),
            path: json_path.into(),
            size: image_size,
            frames,
            clips,
        })
    }

    /// The sheet's name: the files' stem (`mage` for `mage.png`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The JSON file it was read from, as given to [`parse`](Self::parse).
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The image's size in pixels.
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn frames(&self) -> &[SheetFrame] {
        &self.frames
    }

    /// The clips, in file order.
    pub fn clips(&self) -> &[ClipRange] {
        &self.clips
    }

    /// The clip called `name`, or [`Code::UNKNOWN_ASSET`] naming the closest
    /// clip and listing them all.
    pub fn clip(&self, name: &str) -> Result<&ClipRange, Diagnostic> {
        if let Some(clip) = self.clips.iter().find(|c| c.name == name) {
            return Ok(clip);
        }
        let names: Vec<&str> = self.clips.iter().map(|c| c.name.as_str()).collect();
        let available = if names.is_empty() {
            "it has no clips; tag frames in the editor and export the tags".into()
        } else {
            format!("clips: {}", names.join(", "))
        };
        Err(Diagnostic::new(
            Code::UNKNOWN_ASSET,
            format!(
                "{}: sprite sheet {:?} has no clip {name:?}{} ({available})",
                self.path,
                self.name,
                did_you_mean(suggest(name, names.iter().copied())),
            ),
        ))
    }
}

/// Which of `frames` shows `ms` milliseconds after a clip started, playing
/// each for its duration and looping: for durations `[100, 100, 100]`, 0
/// for 0–99 ms, 1 for 100–199 ms, 2 for 200–299 ms, 0 again from 300 ms. 0
/// for no frames.
pub fn frame_at_ms(frames: &[SheetFrame], ms: u64) -> usize {
    let total: u64 = frames.iter().map(|f| u64::from(f.duration_ms)).sum();
    if total == 0 {
        return 0;
    }
    let mut t = ms % total;
    for (i, frame) in frames.iter().enumerate() {
        let d = u64::from(frame.duration_ms);
        if t < d {
            return i;
        }
        t -= d;
    }
    unreachable!("t is less than the total")
}

type Located<T> = Result<T, (usize, String)>;

fn read_frame(value: &Json, at: &str, [w, h]: [u32; 2]) -> Located<SheetFrame> {
    if !matches!(value.kind, Kind::Object(_)) {
        return Err((
            value.line,
            format!("{at} must be an object, found {}", value.describe()),
        ));
    }
    let rect = value
        .get("frame")
        .ok_or_else(|| (value.line, format!("{at} has no \"frame\" rectangle")))?;
    let field = format!("{at}.frame");
    let x = field_u32(rect, "x", &field)?;
    let y = field_u32(rect, "y", &field)?;
    let width = field_u32(rect, "w", &field)?;
    let height = field_u32(rect, "h", &field)?;
    if width == 0 || height == 0 {
        return Err((rect.line, format!("{field} is empty ({width}x{height})")));
    }
    if u64::from(x) + u64::from(width) > u64::from(w) {
        return Err((
            rect.line,
            format!(
                "{field}: x + w = {} is beyond the image width {w}",
                u64::from(x) + u64::from(width)
            ),
        ));
    }
    if u64::from(y) + u64::from(height) > u64::from(h) {
        return Err((
            rect.line,
            format!(
                "{field}: y + h = {} is beyond the image height {h}",
                u64::from(y) + u64::from(height)
            ),
        ));
    }
    for (key, what) in [("rotated", "rotated"), ("trimmed", "trimmed")] {
        if let Some(
            v @ Json {
                kind: Kind::Bool(true),
                ..
            },
        ) = value.get(key)
        {
            return Err((
                v.line,
                format!("{at} is {what}; export without trimming or rotation (\"{key}\": false)"),
            ));
        }
    }
    let duration_ms = match value.get("duration") {
        None => return Err((value.line, format!("{at} has no \"duration\""))),
        Some(_) => field_u32(value, "duration", at)?,
    };
    if duration_ms == 0 {
        let line = value.get("duration").map_or(value.line, |d| d.line);
        return Err((
            line,
            format!("{at}.duration is 0; frames last at least 1 ms"),
        ));
    }
    Ok(SheetFrame {
        x,
        y,
        width,
        height,
        duration_ms,
    })
}

fn read_tag(value: &Json, at: &str, count: usize) -> Located<ClipRange> {
    if !matches!(value.kind, Kind::Object(_)) {
        return Err((
            value.line,
            format!("{at} must be an object, found {}", value.describe()),
        ));
    }
    let name = match value.get("name") {
        Some(Json {
            kind: Kind::String(name),
            ..
        }) if !name.trim().is_empty() => name.clone(),
        Some(Json {
            kind: Kind::String(_),
            line,
        }) => return Err((*line, format!("{at}.name is empty"))),
        Some(v) => {
            return Err((
                v.line,
                format!("{at}.name must be a string, found {}", v.describe()),
            ));
        }
        None => return Err((value.line, format!("{at} has no \"name\""))),
    };
    let from = field_u32(value, "from", at)? as usize;
    let to = field_u32(value, "to", at)? as usize;
    if to >= count {
        let line = value.get("to").map_or(value.line, |v| v.line);
        return Err((
            line,
            format!(
                "{at} ({name:?}): to = {to} is past the last frame, {} (\"to\" is inclusive)",
                count - 1
            ),
        ));
    }
    if from > to {
        return Err((
            value.line,
            format!("{at} ({name:?}): from = {from} is after to = {to}"),
        ));
    }
    match value.get("direction") {
        None => {}
        Some(Json {
            kind: Kind::String(d),
            ..
        }) if d == "forward" => {}
        Some(v) => {
            let found = match &v.kind {
                Kind::String(d) => format!("{d:?}"),
                _ => v.describe().into(),
            };
            return Err((
                v.line,
                format!(
                    "{at} ({name:?}): direction {found} is not supported; clips play \"forward\""
                ),
            ));
        }
    }
    if let Some(v) = value.get("repeat") {
        let unset = matches!(&v.kind, Kind::String(r) if r.is_empty() || r == "0")
            || matches!(v.kind, Kind::Number(n) if n == 0.0);
        if !unset {
            return Err((
                v.line,
                format!(
                    "{at} ({name:?}): repeat counts are not supported; clips loop until the game switches them"
                ),
            ));
        }
    }
    Ok(ClipRange {
        name,
        frames: from..to + 1,
    })
}

/// `object.key` as a whole number from 0 to `u32::MAX`.
fn field_u32(object: &Json, key: &str, at: &str) -> Located<u32> {
    let value = object
        .get(key)
        .ok_or_else(|| (object.line, format!("{at} has no {key:?}")))?;
    match value.kind {
        Kind::Number(n) if n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) => Ok(n as u32),
        Kind::Number(n) => Err((
            value.line,
            format!("{at}.{key} is {n}, expected a whole number of at least 0"),
        )),
        _ => Err((
            value.line,
            format!("{at}.{key} must be a number, found {}", value.describe()),
        )),
    }
}

/// The last component of a path written with `/` or `\`.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `dir/mage.png` for `dir/mage.json`.
fn sibling_png(json_path: &str) -> String {
    match json_path.strip_suffix(".json") {
        Some(stem) => format!("{stem}.png"),
        None => format!("{json_path} (image)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of Aseprite's export: 10 frames of 24×24 in a strip,
    /// `idle` 0–3 at 167 ms and `run` 4–9 at 100 ms.
    fn mage_json() -> String {
        let frames: Vec<String> = (0..10)
            .map(|i| {
                format!(
                    r#"   {{
    "filename": "mage {i}.aseprite",
    "frame": {{ "x": {}, "y": 0, "w": 24, "h": 24 }},
    "rotated": false,
    "trimmed": false,
    "spriteSourceSize": {{ "x": 0, "y": 0, "w": 24, "h": 24 }},
    "sourceSize": {{ "w": 24, "h": 24 }},
    "duration": {}
   }}"#,
                    i * 24,
                    if i < 4 { 167 } else { 100 }
                )
            })
            .collect();
        format!(
            r##"{{ "frames": [
{}
 ],
 "meta": {{
  "app": "http://www.aseprite.org/",
  "image": "mage.png",
  "format": "RGBA8888",
  "size": {{ "w": 240, "h": 24 }},
  "scale": "1",
  "frameTags": [
   {{ "name": "idle", "from": 0, "to": 3, "direction": "forward", "color": "#000000ff" }},
   {{ "name": "run", "from": 4, "to": 9, "direction": "forward", "color": "#000000ff" }}
  ]
 }}
}}
"##,
            frames.join(",\n")
        )
    }

    fn parse(json: &str) -> Result<SheetData, Diagnostic> {
        SheetData::parse("mage", "sprites/mage.json", json, [240, 24])
    }

    fn error(json: &str) -> String {
        let err = parse(json).unwrap_err();
        assert_eq!(err.code, Code::BAD_ASSET, "{err}");
        err.message
    }

    #[test]
    fn reads_the_mage() {
        let sheet = parse(&mage_json()).unwrap();
        assert_eq!(sheet.name(), "mage");
        assert_eq!(sheet.frames().len(), 10);
        assert_eq!(
            sheet.frames()[4],
            SheetFrame {
                x: 96,
                y: 0,
                width: 24,
                height: 24,
                duration_ms: 100
            }
        );
        let run = sheet.clip("run").unwrap();
        assert_eq!(run.frames, 4..10);
        assert_eq!(sheet.clip("idle").unwrap().frames, 0..4);
    }

    #[test]
    fn run_starts_at_frame_4_advances_every_100_ms_and_wraps_at_600() {
        let sheet = parse(&mage_json()).unwrap();
        let run = &sheet.frames()[sheet.clip("run").unwrap().frames.clone()];
        let first = 4;
        let at = |ms| first + frame_at_ms(run, ms);
        assert_eq!(at(0), 4);
        assert_eq!(at(99), 4);
        assert_eq!(at(100), 5);
        assert_eq!(at(599), 9);
        assert_eq!(at(600), 4);
        assert_eq!(at(1_000_000_050), 4 + (1_000_000_050 % 600 / 100) as usize);
        let idle = &sheet.frames()[0..4];
        assert_eq!(frame_at_ms(idle, 166), 0);
        assert_eq!(frame_at_ms(idle, 167), 1);
        assert_eq!(frame_at_ms(idle, 668), 0);
        assert_eq!(frame_at_ms(&[], 5), 0);
    }

    #[test]
    fn an_unknown_clip_suggests_and_lists() {
        let sheet = parse(&mage_json()).unwrap();
        let err = sheet.clip("running").unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_ASSET);
        assert_eq!(
            err.message,
            "sprites/mage.json: sprite sheet \"mage\" has no clip \"running\" (clips: idle, run)"
        );
        assert!(
            sheet
                .clip("rnu")
                .unwrap_err()
                .message
                .contains("did you mean \"run\"?")
        );
        let bare = parse(&mage_json().replace("\"frameTags\"", "\"otherTags\"")).unwrap();
        assert!(
            bare.clip("run")
                .unwrap_err()
                .message
                .contains("it has no clips")
        );
    }

    #[test]
    fn a_rectangle_past_the_right_edge_names_its_line() {
        let json = mage_json().replace(
            r#""x": 216, "y": 0, "w": 24"#,
            r#""x": 224, "y": 0, "w": 24"#,
        );
        let line = json.lines().position(|l| l.contains("\"x\": 224")).unwrap() + 1;
        assert_eq!(
            error(&json),
            format!(
                "sprites/mage.json:{line}: frames[9].frame: x + w = 248 is beyond the image width 240"
            )
        );
    }

    #[test]
    fn to_equal_to_the_frame_count_is_out_of_range() {
        let json = mage_json().replace(r#""from": 4, "to": 9"#, r#""from": 4, "to": 10"#);
        let line = json.lines().position(|l| l.contains("\"to\": 10")).unwrap() + 1;
        assert_eq!(
            error(&json),
            format!(
                "sprites/mage.json:{line}: meta.frameTags[1] (\"run\"): to = 10 is past the last \
                 frame, 9 (\"to\" is inclusive)"
            )
        );
    }

    #[test]
    fn refuses_what_the_contract_leaves_out() {
        let mage = mage_json();
        let cases: &[(&str, &str, &str)] = &[
            (
                "\"duration\": 100",
                "\"duration\": 0",
                "frames[4].duration is 0",
            ),
            (
                "\"rotated\": false",
                "\"rotated\": true",
                "frames[0] is rotated",
            ),
            (
                "\"trimmed\": false",
                "\"trimmed\": true",
                "frames[0] is trimmed",
            ),
            (
                "\"w\": 24, \"h\": 24 },\n    \"rotated\"",
                "\"w\": 0, \"h\": 24 },\n    \"rotated\"",
                "frames[0].frame is empty (0x24)",
            ),
            (
                "\"x\": 0, \"y\": 0, \"w\": 24",
                "\"x\": -1, \"y\": 0, \"w\": 24",
                "frames[0].frame.x is -1",
            ),
            (
                "\"name\": \"run\"",
                "\"name\": \"idle\"",
                "a second clip named \"idle\"",
            ),
            (
                "\"name\": \"run\"",
                "\"name\": \"\"",
                "meta.frameTags[1].name is empty",
            ),
            (
                "\"from\": 4, \"to\": 9",
                "\"from\": 5, \"to\": 4",
                "from = 5 is after to = 4",
            ),
            (
                "\"direction\": \"forward\", \"color\": \"#000000ff\" },\n   { \"name\": \"run\"",
                "\"direction\": \"pingpong\", \"color\": \"#000000ff\" },\n   { \"name\": \"run\"",
                "direction \"pingpong\" is not supported",
            ),
            (
                "\"color\": \"#000000ff\" }\n  ]",
                "\"color\": \"#000000ff\", \"repeat\": \"2\" }\n  ]",
                "repeat counts are not supported",
            ),
            (
                "\"image\": \"mage.png\"",
                "\"image\": \"hero.png\"",
                "meta.image is \"hero.png\", expected the sheet's own image \"mage.png\"",
            ),
            (
                "\"w\": 240, \"h\": 24",
                "\"w\": 240, \"h\": 32",
                "meta.size is 240x32 but sprites/mage.png is 240x24",
            ),
            (
                "\"frames\": [",
                "\"frames\": {\"a\": 1}, \"x\": [",
                "Aseprite's \"Hash\" layout",
            ),
        ];
        for (from, to, expected) in cases {
            assert!(mage.contains(from), "fixture lacks {from:?}");
            let message = error(&mage.replacen(from, to, 1));
            assert!(
                message.contains(expected),
                "{expected:?} not in {message:?}"
            );
        }
        assert!(error("{").starts_with("sprites/mage.json:1: "));
        assert!(error("[]").contains("expected an object"));
        assert!(error(r#"{"frames": [], "meta": {}}"#).contains("\"frames\" is empty"));
        // A path in meta.image is fine as long as it names this sheet's PNG.
        parse(&mage.replace(
            "\"image\": \"mage.png\"",
            "\"image\": \"assets/sprites/mage.png\"",
        ))
        .unwrap();
    }

    #[test]
    fn refuses_sheets_too_large_for_webgl2() {
        let err = SheetData::parse("big", "a/big.json", "{}", [4096, 16]).unwrap_err();
        assert_eq!(err.code, Code::BAD_ASSET);
        assert!(
            err.message
                .starts_with("a/big.png: 4096x16 is larger than 2048x2048"),
            "{err}"
        );
    }
}
