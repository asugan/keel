use std::fmt::Write as _;
use std::path::PathBuf;

use keel_core::{Checkpoint, State, Value};

/// Summary of a run, printed as one JSON line for agents and CI.
#[derive(Debug, Clone, PartialEq)]
pub struct RunReport {
    pub adapter: String,
    pub backend: String,
    pub device_type: String,
    pub surface_format: String,
    pub present_mode: String,
    /// Final window size in physical pixels.
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    /// Frames drawn and presented.
    pub frames: u64,
    /// Frames skipped (minimised, occluded, swapchain rebuilt).
    pub skipped: u64,
    /// Fixed simulation steps run.
    pub ticks: u64,
    pub seed: u64,
    pub tick_hz: u32,
    /// Inputs applied that changed something (see
    /// `Session::inputs_applied`).
    pub inputs: u64,
    /// The state hash after the last tick.
    pub checkpoint: Option<Checkpoint>,
    /// Checkpoints of the played replay that were reached and matched.
    pub checks: u64,
    /// The first replay checkpoint that did not match, if one did not.
    pub diverged_at: Option<u64>,
    /// The state fields selected with `--fields`, after the last tick.
    pub state: Option<State>,
    /// The replay file played back, if any.
    pub replay: Option<PathBuf>,
    /// The replay file written at the end, if one was.
    pub record: Option<PathBuf>,
    /// From calling `run` to the first presented frame.
    pub startup_ms: f64,
    /// Browser only: from the start of page navigation to the first
    /// presented frame, including downloading and compiling the WASM.
    pub page_first_frame_ms: Option<f64>,
    pub elapsed_ms: f64,
    /// Time between presented frames (includes waiting for vsync).
    pub frame_interval: FrameStats,
    /// CPU time spent in update and render per frame.
    pub frame_cpu: FrameStats,
    pub screenshot: Option<PathBuf>,
    /// Why the run did not finish normally, if it did not.
    pub error: Option<String>,
}

/// Millisecond statistics over a set of frames.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStats {
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

impl FrameStats {
    pub fn from_samples(samples_ms: &[f64]) -> Self {
        if samples_ms.is_empty() {
            return Self::default();
        }
        let mut sorted = samples_ms.to_vec();
        sorted.sort_by(f64::total_cmp);
        let p95_index = ((sorted.len() as f64 * 0.95).ceil() as usize).clamp(1, sorted.len()) - 1;
        Self {
            avg_ms: sorted.iter().sum::<f64>() / sorted.len() as f64,
            p95_ms: sorted[p95_index],
            max_ms: sorted[sorted.len() - 1],
        }
    }

    fn write_json(&self, out: &mut String) {
        let _ = write!(
            out,
            "{{\"avg_ms\":{:.3},\"p95_ms\":{:.3},\"max_ms\":{:.3}}}",
            self.avg_ms, self.p95_ms, self.max_ms
        );
    }
}

impl RunReport {
    /// The report as a single line of JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{");
        let field = |out: &mut String, name: &str| {
            if out.len() > 1 {
                out.push(',');
            }
            write_str(out, name);
            out.push(':');
        };
        for (name, value) in [
            ("adapter", &self.adapter),
            ("backend", &self.backend),
            ("device_type", &self.device_type),
            ("surface_format", &self.surface_format),
            ("present_mode", &self.present_mode),
        ] {
            field(&mut out, name);
            write_str(&mut out, value);
        }
        for (name, value) in [
            ("width", u64::from(self.width)),
            ("height", u64::from(self.height)),
            ("frames", self.frames),
            ("skipped", self.skipped),
            ("ticks", self.ticks),
            ("seed", self.seed),
            ("tick_hz", u64::from(self.tick_hz)),
            ("inputs", self.inputs),
        ] {
            field(&mut out, name);
            let _ = write!(out, "{value}");
        }
        for (name, value) in [
            ("scale_factor", self.scale_factor),
            ("startup_ms", self.startup_ms),
            ("elapsed_ms", self.elapsed_ms),
        ] {
            field(&mut out, name);
            let _ = write!(out, "{value:.3}");
        }
        field(&mut out, "page_first_frame_ms");
        match self.page_first_frame_ms {
            Some(ms) => {
                let _ = write!(out, "{ms:.3}");
            }
            None => out.push_str("null"),
        }
        field(&mut out, "frame_interval");
        self.frame_interval.write_json(&mut out);
        field(&mut out, "frame_cpu");
        self.frame_cpu.write_json(&mut out);
        out.push(',');
        write_checks(
            &mut out,
            self.checkpoint,
            self.checks,
            self.diverged_at,
            self.state.as_ref(),
        );
        for (name, path) in [
            ("replay", &self.replay),
            ("record", &self.record),
            ("screenshot", &self.screenshot),
        ] {
            field(&mut out, name);
            write_opt(
                &mut out,
                path.as_ref().map(|p| p.to_string_lossy()).as_deref(),
            );
        }
        field(&mut out, "error");
        write_opt(&mut out, self.error.as_deref());
        out.push('}');
        out
    }
}

/// Summary of a headless `--ticks` run (see [`crate::run_ticks`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TickReport {
    pub seed: u64,
    pub tick_hz: u32,
    /// Content revision the simulation ran with.
    pub content: Option<String>,
    /// Game settings the simulation declared and got, sorted by name.
    pub settings: Vec<(String, String)>,
    /// Ticks actually run.
    pub ticks: u64,
    /// Inputs applied that changed something (from a replay).
    pub inputs: u64,
    /// Simulated seconds (`ticks / tick_hz`).
    pub sim_seconds: f64,
    /// Wall-clock time for setup and all ticks.
    pub elapsed_ms: f64,
    /// The state hash after the last tick.
    pub checkpoint: Option<Checkpoint>,
    /// Checkpoints of the played replay that were reached and matched.
    pub checks: u64,
    /// The first replay checkpoint that did not match, if one did not.
    pub diverged_at: Option<u64>,
    /// The state fields selected with `--fields`, after the last tick.
    pub state: Option<State>,
    /// The replay file played back, if any.
    pub replay: Option<PathBuf>,
    /// The replay file written at the end, if one was.
    pub record: Option<PathBuf>,
    pub error: Option<String>,
}

impl TickReport {
    /// The report as a single line of JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        let _ = write!(
            out,
            "{{\"seed\":{},\"tick_hz\":{},\"content\":",
            self.seed, self.tick_hz
        );
        write_opt(&mut out, self.content.as_deref());
        out.push_str(",\"settings\":{");
        for (i, (name, value)) in self.settings.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_str(&mut out, name);
            out.push(':');
            write_str(&mut out, value);
        }
        let _ = write!(
            out,
            "}},\"ticks\":{},\"inputs\":{},\"sim_seconds\":{:.3},\"elapsed_ms\":{:.3}",
            self.ticks, self.inputs, self.sim_seconds, self.elapsed_ms
        );
        out.push(',');
        write_checks(
            &mut out,
            self.checkpoint,
            self.checks,
            self.diverged_at,
            self.state.as_ref(),
        );
        for (name, value) in [
            ("replay", self.replay.as_ref().map(|p| p.to_string_lossy())),
            ("record", self.record.as_ref().map(|p| p.to_string_lossy())),
        ] {
            let _ = write!(out, ",\"{name}\":");
            write_opt(&mut out, value.as_deref());
        }
        out.push_str(",\"error\":");
        write_opt(&mut out, self.error.as_deref());
        out.push('}');
        out
    }
}

/// `"checkpoint":"HASH","checks":N,"diverged_at":TICK,"state":{...}`, with
/// `null` for what is missing. State values keep their JSON type; floats
/// that JSON cannot hold (NaN, infinities) become strings.
fn write_checks(
    out: &mut String,
    checkpoint: Option<Checkpoint>,
    checks: u64,
    diverged_at: Option<u64>,
    state: Option<&State>,
) {
    out.push_str("\"checkpoint\":");
    match checkpoint {
        Some(c) => {
            let _ = write!(out, "\"{:016x}\"", c.hash);
        }
        None => out.push_str("null"),
    }
    let _ = write!(out, ",\"checks\":{checks},\"diverged_at\":");
    match diverged_at {
        Some(tick) => {
            let _ = write!(out, "{tick}");
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"state\":");
    let Some(state) = state else {
        out.push_str("null");
        return;
    };
    out.push('{');
    for (i, (name, value)) in state.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_str(out, name);
        out.push(':');
        let float = |out: &mut String, v: f64, text: String| {
            if v.is_finite() {
                out.push_str(&text);
            } else {
                write_str(out, &text);
            }
        };
        match value {
            Value::Bool(v) => {
                let _ = write!(out, "{v}");
            }
            Value::Int(v) => {
                let _ = write!(out, "{v}");
            }
            Value::UInt(v) => {
                let _ = write!(out, "{v}");
            }
            Value::F32(v) => float(out, f64::from(*v), v.to_string()),
            Value::F64(v) => float(out, *v, v.to_string()),
            Value::Str(v) => write_str(out, v),
        }
    }
    out.push('}');
}

/// Writes a JSON string literal, or `null`.
fn write_opt(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => write_str(out, s),
        None => out.push_str("null"),
    }
}

/// `{"error": message}`, for runs that failed before they had a report.
pub(crate) fn error_json(message: &str) -> String {
    let mut json = String::from("{\"error\":");
    write_str(&mut json, message);
    json.push('}');
    json
}

/// Writes `s` as a JSON string literal.
pub(crate) fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_over_samples() {
        let samples: Vec<f64> = (1..=100).map(f64::from).collect();
        let s = FrameStats::from_samples(&samples);
        assert_eq!(s.avg_ms, 50.5);
        assert_eq!(s.p95_ms, 95.0);
        assert_eq!(s.max_ms, 100.0);
        assert_eq!(FrameStats::from_samples(&[]), FrameStats::default());
    }

    #[test]
    fn strings_are_escaped() {
        let mut out = String::new();
        write_str(&mut out, "a\"b\\c\nd\u{1}é");
        assert_eq!(out, r#""a\"b\\c\nd\u0001é""#);
    }

    #[test]
    fn report_is_one_json_object() {
        let report = RunReport {
            adapter: "GPU \"X\"".into(),
            backend: "Vulkan".into(),
            device_type: "DiscreteGpu".into(),
            surface_format: "Bgra8UnormSrgb".into(),
            present_mode: "Fifo".into(),
            width: 10,
            height: 20,
            scale_factor: 1.0,
            frames: 3,
            skipped: 0,
            ticks: 3,
            seed: 7,
            tick_hz: 60,
            inputs: 2,
            replay: Some("in.replay".into()),
            record: None,
            startup_ms: 1.0,
            page_first_frame_ms: None,
            elapsed_ms: 2.0,
            frame_interval: FrameStats::default(),
            frame_cpu: FrameStats::default(),
            checkpoint: Some(Checkpoint {
                tick: 3,
                hash: 0xab,
            }),
            checks: 1,
            diverged_at: None,
            state: None,
            screenshot: None,
            error: Some("boom".into()),
        };
        let json = report.to_json();
        assert!(json.starts_with("{\"adapter\":\"GPU \\\"X\\\"\","));
        assert!(json.contains(",\"frames\":3,"));
        assert!(json.contains(",\"ticks\":3,\"seed\":7,\"tick_hz\":60,\"inputs\":2,"));
        assert!(json.contains(
            ",\"checkpoint\":\"00000000000000ab\",\"checks\":1,\"diverged_at\":null,\"state\":null,"
        ));
        assert!(json.contains(
            ",\"replay\":\"in.replay\",\"record\":null,\"screenshot\":null,\"error\":\"boom\"}"
        ));
        assert!(!json.contains('\n'));
    }

    #[test]
    fn state_values_keep_their_json_type() {
        struct S;
        impl keel_core::Simulation for S {
            fn new(_: &mut keel_core::Setup<'_>) -> Self {
                S
            }
            fn step(&mut self, _: &mut keel_core::Tick<'_>) {}
            fn inspect(&self, s: &mut keel_core::Inspector<'_>) {
                s.field("alive", true);
                s.field("hp", -3);
                s.field("x", 1.5f32);
                s.field("tiny", 0.1f32);
                s.field("nan", f64::NAN);
                s.field("name", "a\"b");
            }
        }
        let mut out = String::new();
        let state = State::of(&S);
        write_checks(
            &mut out,
            Some(Checkpoint { tick: 0, hash: 1 }),
            0,
            None,
            Some(&state),
        );
        assert_eq!(
            out,
            r#""checkpoint":"0000000000000001","checks":0,"diverged_at":null,"state":{"alive":true,"hp":-3,"x":1.5,"tiny":0.1,"nan":"NaN","name":"a\"b"}"#
        );
    }

    #[test]
    fn tick_report_json() {
        let report = TickReport {
            seed: 42,
            tick_hz: 60,
            content: Some("rev-1".into()),
            settings: vec![("A".into(), "1".into()), ("B".into(), "x\"y".into())],
            ticks: 600,
            inputs: 4,
            sim_seconds: 10.0,
            elapsed_ms: 1.5,
            checkpoint: None,
            checks: 0,
            diverged_at: Some(60),
            state: None,
            replay: None,
            record: Some("out/run.replay".into()),
            error: None,
        };
        assert_eq!(
            report.to_json(),
            r#"{"seed":42,"tick_hz":60,"content":"rev-1","settings":{"A":"1","B":"x\"y"},"ticks":600,"inputs":4,"sim_seconds":10.000,"elapsed_ms":1.500,"checkpoint":null,"checks":0,"diverged_at":60,"state":null,"replay":null,"record":"out/run.replay","error":null}"#
        );
    }
}
