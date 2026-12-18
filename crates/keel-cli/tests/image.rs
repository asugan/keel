//! `keel image compare` as a process: exit status, the JSON line, the stderr
//! line and the diff image.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

const BG: [u8; 4] = [34, 35, 55, 255];
const ORANGE: [u8; 4] = [255, 137, 61, 255];

struct Run {
    status: i32,
    json: Value,
    stderr: String,
}

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("image-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a `w`×`h` RGBA PNG of `BG` with a filled `rect` (x, y, w, h).
fn png(path: &Path, w: u32, h: u32, rect: Option<(u32, u32, u32, u32, [u8; 4])>) {
    let mut pixels = BG.repeat((w * h) as usize);
    if let Some((rx, ry, rw, rh, color)) = rect {
        for y in ry..ry + rh {
            for x in rx..rx + rw {
                let i = ((y * w + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
}

fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn keel(dir: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_keel"))
        .args(["image", "compare"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "one JSON line: {stdout}");
    Run {
        status: out.status.code().unwrap_or(-1),
        json: serde_json::from_str(&stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

#[test]
fn matching_images_pass_quietly() {
    let dir = dir("match");
    png(
        &dir.join("a.png"),
        40,
        30,
        Some((5, 5, 4, 4, [35, 35, 54, 255])),
    );
    png(&dir.join("b.png"), 40, 30, None);
    let run = keel(&dir, &["a.png", "b.png", "--diff", "out/diff.png"]);
    assert_eq!(run.status, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "", "success is quiet on stderr");
    assert_eq!(
        run.json,
        json!({
            "schema": 1,
            "actual": "a.png",
            "expected": "b.png",
            "width": 40,
            "height": 30,
            "region": {"x": 0, "y": 0, "w": 40, "h": 30},
            "tolerance": 1,
            "compared": 1200,
            "differing": 0,
            "max_diff": 1,
            "first_difference": null,
            "bounds": null,
            "diff": "out/diff.png",
            "error_code": null,
            "error": null,
        })
    );
    // Written on success too, with the parent directory created.
    let (w, h, pixels) = read_png(&dir.join("out/diff.png"));
    assert_eq!((w, h), (40, 30));
    assert!(!pixels.as_chunks::<4>().0.contains(&[255, 0, 255, 255]));
}

#[test]
fn a_mismatch_fails_with_e407_and_a_magenta_diff() {
    let dir = dir("mismatch");
    png(&dir.join("a.png"), 64, 48, Some((20, 10, 6, 5, ORANGE)));
    png(&dir.join("b.png"), 64, 48, None);
    let run = keel(
        &dir,
        &[
            "a.png",
            "b.png",
            "--region",
            "16,8,32,32",
            "--diff",
            "diff.png",
        ],
    );
    assert_eq!(run.status, 1, "{}", run.stderr);
    assert_eq!(run.json["error_code"], "E407");
    assert_eq!(run.json["differing"], 30);
    assert_eq!(run.json["compared"], 32 * 32);
    assert_eq!(run.json["max_diff"], 221);
    assert_eq!(
        run.json["first_difference"],
        json!({"x": 20, "y": 10, "actual": ORANGE, "expected": BG})
    );
    assert_eq!(
        run.json["bounds"],
        json!({"x": 20, "y": 10, "w": 6, "h": 5})
    );
    assert_eq!(
        run.json["region"],
        json!({"x": 16, "y": 8, "w": 32, "h": 32})
    );
    assert_eq!(
        run.stderr,
        "error[E407]: a.png: 30 pixels differ from b.png in 16,8,32,32 by up to 221 \
         (tolerance 1); first at (20, 10): [255,137,61,255] vs [34,35,55,255]\n"
    );
    assert_eq!(
        run.json["error"],
        run.stderr["error[E407]: ".len()..].trim_end()
    );
    let (w, _, pixels) = read_png(&dir.join("diff.png"));
    let pixel = |x: u32, y: u32| pixels.as_chunks::<4>().0[(y * w + x) as usize];
    assert_eq!(pixel(20, 10), [255, 0, 255, 255]);
    assert_eq!(pixel(25, 14), [255, 0, 255, 255]);
    let [pale, ..] = pixel(30, 30);
    let [dark, ..] = pixel(2, 2);
    assert!(
        dark < pale,
        "outside the region is darker: {dark} vs {pale}"
    );

    // A region beside the rectangle passes.
    let run = keel(&dir, &["a.png", "b.png", "--region", "30,0,34,48"]);
    assert_eq!(run.status, 0, "{}", run.stderr);
    assert_eq!(run.json["differing"], 0);
    assert_eq!(run.json["diff"], Value::Null);
}

#[test]
fn review_crops_actual_unless_changes_extend_outside_the_region() {
    let dir = dir("review");
    png(&dir.join("a.png"), 64, 48, Some((20, 10, 6, 5, ORANGE)));
    png(&dir.join("b.png"), 64, 48, None);
    for (region, outside, status, size) in [
        ("20,10,6,5", 0, 1, (6, 5)),
        ("20,10,5,5", 5, 1, (64, 48)),
        ("0,0,4,4", 30, 0, (64, 48)),
    ] {
        let run = keel(
            &dir,
            &[
                "a.png",
                "b.png",
                "--region",
                region,
                "--review",
                "review.png",
            ],
        );
        assert_eq!(run.status, status, "{}", run.stderr);
        assert_eq!(run.json["outside_differing"], outside);
        let (w, h, pixels) = read_png(&dir.join("review.png"));
        assert_eq!((w, h), size);
        let offset = if outside == 0 { 0 } else { (10 * 64 + 20) * 4 };
        assert_eq!(pixels[offset..offset + 4], ORANGE);
    }
}

#[test]
fn bad_images_and_regions_exit_with_3() {
    let dir = dir("bad");
    png(&dir.join("a.png"), 40, 30, None);
    png(&dir.join("small.png"), 20, 30, None);
    std::fs::write(dir.join("text.png"), "not a png").unwrap();

    let run = keel(&dir, &["a.png", "small.png"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E312"))
    );
    assert!(
        run.stderr
            .starts_with("error[E312]: a.png is 40x30 but small.png is 20x30"),
        "{}",
        run.stderr
    );
    assert_eq!(run.json["compared"], Value::Null);

    let run = keel(&dir, &["a.png", "text.png"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E312"))
    );
    assert!(
        run.stderr.starts_with("error[E312]: text.png: "),
        "{}",
        run.stderr
    );

    let run = keel(&dir, &["a.png", "a.png", "--region", "30,20,20,5"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E312"))
    );
    assert_eq!(
        run.json["error"],
        "--region 30,20,20,5 reaches outside a.png (40x30): it ends at x 50, y 25"
    );
    let run = keel(&dir, &["a.png", "a.png", "--region", "0,0,0,5"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E312"))
    );

    let run = keel(&dir, &["a.png", "missing.png"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (3, Some("E301"))
    );
    assert!(
        run.stderr.contains("could not read missing.png"),
        "{}",
        run.stderr
    );
}

#[test]
fn usage_and_write_errors_have_their_codes() {
    let dir = dir("usage");
    png(&dir.join("a.png"), 8, 8, None);

    let run = keel(&dir, &["a.png", "a.png", "--regoin", "0,0,1,1"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (2, Some("E101"))
    );
    assert!(
        run.stderr.contains("did you mean \"--region\"?"),
        "{}",
        run.stderr
    );
    let run = keel(&dir, &["a.png", "a.png", "--tolerance"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (2, Some("E102"))
    );
    assert!(
        run.stderr.contains("--tolerance needs a value"),
        "{}",
        run.stderr
    );

    // The diff's parent is a file.
    std::fs::write(dir.join("blocker"), "").unwrap();
    let run = keel(&dir, &["a.png", "a.png", "--diff", "blocker/diff.png"]);
    assert_eq!(
        (run.status, run.json["error_code"].as_str()),
        (4, Some("E506"))
    );
    assert_eq!(run.json["differing"], 0);
    assert_eq!(run.json["diff"], Value::Null);
}
