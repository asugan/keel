//! Sounds: the names a simulation plays, WAV data and a mixer.
//!
//! A simulation declares the sounds it plays in
//! [`crate::Simulation::SOUNDS`] and plays them by name with
//! [`crate::Tick::play`]. Playing a sound is an event, not state: it never
//! changes checkpoints, and [`crate::Session::played`] counts how often each
//! one played, so tests and scenarios (`expect 60 @sound.hit = 1`) check
//! sounds without an audio device. The view loads one file per name and the
//! runner plays it.
//!
//! [`SoundData`] reads and checks a WAV file; [`Mixer`] adds playing sounds
//! together into an output buffer, and is what native audio output runs.

use crate::SimError;
use crate::diag::{Code, Diagnostic};

/// Most sounds one simulation can declare.
pub const MAX_SOUNDS: usize = 64;

/// The validated sound names of a simulation ([`crate::Simulation::SOUNDS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sounds {
    names: &'static [&'static str],
}

impl Sounds {
    /// Checks that there are at most [`MAX_SOUNDS`] names, each unique,
    /// non-empty and without whitespace, `@` or `.` (they appear in
    /// scenarios as `@sound.NAME`).
    pub fn new(names: &'static [&'static str]) -> Result<Self, SimError> {
        if names.len() > MAX_SOUNDS {
            return Err(SimError::BadSounds(format!(
                "{} sounds declared, at most {MAX_SOUNDS} allowed",
                names.len()
            )));
        }
        for (i, name) in names.iter().enumerate() {
            if name.is_empty()
                || name
                    .chars()
                    .any(|c| c.is_whitespace() || c == '@' || c == '.')
            {
                return Err(SimError::BadSounds(format!(
                    "invalid sound name {name:?} (must be non-empty, without whitespace, \
                     \"@\" or \".\")"
                )));
            }
            if names[..i].contains(name) {
                return Err(SimError::BadSounds(format!(
                    "sound {name:?} declared twice"
                )));
            }
        }
        Ok(Self { names })
    }

    /// The index of `name` in the declaration.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| *n == name)
    }

    /// Like [`Sounds::find`], with an error that suggests the closest name
    /// and lists the declared ones.
    pub fn get(&self, name: &str) -> Result<usize, SimError> {
        self.find(name).ok_or_else(|| SimError::UnknownSound {
            name: name.to_string(),
            declared: crate::error::name_list(self.names),
            suggestion: crate::diag::suggest(name, self.names.iter().copied()).map(String::from),
        })
    }

    pub fn names(&self) -> &'static [&'static str] {
        self.names
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// The sounds played during the current tick and how often each played so
/// far; kept by a [`crate::Session`].
#[derive(Debug, Clone)]
pub(crate) struct SoundLog {
    pub(crate) sounds: Sounds,
    /// Indices played during the last tick, in order.
    pub(crate) tick: Vec<u8>,
    /// Plays so far, by index.
    pub(crate) counts: Vec<u64>,
}

impl SoundLog {
    pub(crate) fn new(sounds: Sounds) -> Self {
        Self {
            sounds,
            tick: Vec::new(),
            counts: vec![0; sounds.len()],
        }
    }

    pub(crate) fn play(&mut self, name: &str) {
        match self.sounds.get(name) {
            Ok(index) => {
                self.tick
                    .push(u8::try_from(index).expect("at most MAX_SOUNDS"));
                self.counts[index] += 1;
            }
            Err(err) => panic!("{err}"),
        }
    }
}

/// Lowest and highest sample rates [`SoundData::parse_wav`] accepts.
pub const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// A decoded sound: mono or stereo samples in `-1..=1` at their own rate.
#[derive(Clone, PartialEq, Debug)]
pub struct SoundData {
    name: String,
    rate: u32,
    channels: u16,
    /// Interleaved, `channels` per frame.
    samples: Vec<f32>,
}

impl SoundData {
    /// Mono or stereo samples at `rate` per second, interleaved left, right
    /// for stereo.
    ///
    /// # Panics
    ///
    /// If `channels` is not 1 or 2, or `samples` is not a whole number of
    /// frames.
    pub fn new(name: impl Into<String>, rate: u32, channels: u16, samples: Vec<f32>) -> Self {
        assert!(matches!(channels, 1 | 2), "{channels} channels");
        assert!(
            samples.len().is_multiple_of(usize::from(channels)),
            "a partial frame"
        );
        Self {
            name: name.into(),
            rate,
            channels,
            samples,
        }
    }

    /// Reads WAV file `bytes` (from `path`, for messages) as sound `name`.
    ///
    /// Takes uncompressed PCM, 8, 16, 24 or 32 bits per sample, or 32-bit
    /// float, mono or stereo, at 8 to 192 kHz: what audio editors and sfxr
    /// export. Anything else, and a file that is not WAV or has no samples,
    /// is [`Code::BAD_ASSET`] naming the file.
    pub fn parse_wav(name: &str, path: &str, bytes: &[u8]) -> Result<Self, Diagnostic> {
        let bad = |message: String| Diagnostic::new(Code::BAD_ASSET, format!("{path}: {message}"));
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(bad(
                "not a WAV file (expected \"RIFF\" and \"WAVE\" at the start)".into(),
            ));
        }
        let mut format = None;
        let mut rest = &bytes[12..];
        while rest.len() >= 8 {
            let id = &rest[0..4];
            let size = u32::from_le_bytes(rest[4..8].try_into().expect("4 bytes")) as usize;
            let body = &rest[8..];
            let Some(chunk) = body.get(..size) else {
                return Err(bad(format!(
                    "chunk {:?} says it has {size} bytes, but only {} follow",
                    String::from_utf8_lossy(id),
                    body.len()
                )));
            };
            match id {
                b"fmt " => format = Some(Format::parse(chunk).map_err(bad)?),
                b"data" => {
                    let format = format.ok_or_else(|| {
                        bad("the \"data\" chunk comes before the \"fmt \" chunk".into())
                    })?;
                    let samples = format.decode(chunk).map_err(bad)?;
                    if samples.is_empty() {
                        return Err(bad("the sound has no samples".into()));
                    }
                    return Ok(Self::new(name, format.rate, format.channels, samples));
                }
                _ => {}
            }
            // Chunks are padded to an even size.
            rest = body.get(size + size % 2..).unwrap_or(&[]);
        }
        Err(bad(match format {
            None => "no \"fmt \" chunk".into(),
            Some(_) => "no \"data\" chunk".into(),
        }))
    }

    /// The name it is played by: the file's stem.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Frames per second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// 1 (mono) or 2 (stereo).
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Interleaved samples, [`channels`](Self::channels) per frame.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Frames (samples per channel).
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    /// Length in whole milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.frames() as u64 * 1000 / u64::from(self.rate)
    }

    /// Frame `i` as left and right; mono plays on both.
    fn stereo(&self, i: usize) -> [f32; 2] {
        match self.channels {
            1 => [self.samples[i]; 2],
            _ => [self.samples[2 * i], self.samples[2 * i + 1]],
        }
    }
}

#[derive(Clone, Copy)]
struct Format {
    channels: u16,
    rate: u32,
    bits: u16,
    float: bool,
}

impl Format {
    fn parse(chunk: &[u8]) -> Result<Self, String> {
        if chunk.len() < 16 {
            return Err(format!(
                "the \"fmt \" chunk has {} bytes, at least 16 expected",
                chunk.len()
            ));
        }
        let u16_at = |i: usize| u16::from_le_bytes([chunk[i], chunk[i + 1]]);
        let mut tag = u16_at(0);
        let channels = u16_at(2);
        let rate = u32::from_le_bytes(chunk[4..8].try_into().expect("4 bytes"));
        let bits = u16_at(14);
        // WAVE_FORMAT_EXTENSIBLE keeps the real format at the start of its
        // sub-format GUID.
        if tag == 0xFFFE && chunk.len() >= 26 {
            tag = u16_at(24);
        }
        let float = match (tag, bits) {
            (1, 8 | 16 | 24 | 32) => false,
            (3, 32) => true,
            (1 | 3, bits) => {
                return Err(format!(
                    "{bits}-bit {} samples are not supported; use 8, 16, 24 or 32-bit PCM \
                     or 32-bit float",
                    if tag == 3 { "float" } else { "PCM" }
                ));
            }
            (tag, _) => {
                return Err(format!(
                    "compressed WAV (format {tag}) is not supported; export uncompressed PCM"
                ));
            }
        };
        if !matches!(channels, 1 | 2) {
            return Err(format!(
                "{channels} channels are not supported; use mono or stereo"
            ));
        }
        if !SAMPLE_RATES.contains(&rate) {
            return Err(format!(
                "a sample rate of {rate} Hz is not supported; use {} to {} Hz",
                SAMPLE_RATES.start(),
                SAMPLE_RATES.end()
            ));
        }
        Ok(Self {
            channels,
            rate,
            bits,
            float,
        })
    }

    fn decode(self, data: &[u8]) -> Result<Vec<f32>, String> {
        let width = usize::from(self.bits / 8);
        let frame = width * usize::from(self.channels);
        if !data.len().is_multiple_of(frame) {
            return Err(format!(
                "the \"data\" chunk has {} bytes, not a whole number of {frame}-byte frames",
                data.len()
            ));
        }
        let samples = data.chunks_exact(width);
        Ok(match (self.bits, self.float) {
            (8, _) => samples.map(|s| (f32::from(s[0]) - 128.0) / 128.0).collect(),
            (16, _) => samples
                .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0)
                .collect(),
            (24, _) => samples
                .map(|s| (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0)
                .collect(),
            (_, false) => samples
                .map(|s| {
                    (f64::from(i32::from_le_bytes([s[0], s[1], s[2], s[3]])) / 2_147_483_648.0)
                        as f32
                })
                .collect(),
            (_, true) => samples
                .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]).clamp(-1.0, 1.0))
                .map(|s| if s.is_nan() { 0.0 } else { s })
                .collect(),
        })
    }
}

/// Most sounds a [`Mixer`] plays at once; a new one stops the oldest.
pub const MAX_VOICES: usize = 32;

/// Adds playing sounds together into stereo frames at one output rate.
///
/// ```
/// use keel_core::sound::{Mixer, SoundData};
///
/// let beep = SoundData::new("beep", 8_000, 1, vec![0.5; 800]); // 0.1 s
/// let mut mixer = Mixer::new(16_000);
/// let beep = mixer.add(&beep, 0.5);
/// mixer.play(beep);
/// let mut out = [[0.0; 2]; 2000];
/// mixer.mix(&mut out);
/// assert_eq!(out[0], [0.25, 0.25]);
/// assert_eq!(out[1599], [0.25, 0.25]);
/// assert_eq!(out[1600], [0.0, 0.0]); // 0.1 s at 16 kHz
/// assert_eq!(mixer.voices(), 0);
/// ```
#[derive(Debug, Clone)]
pub struct Mixer {
    rate: u32,
    sounds: Vec<Vec<[f32; 2]>>,
    /// Sound index and next frame, oldest first.
    voices: Vec<(usize, usize)>,
}

impl Mixer {
    /// A mixer producing `rate` frames per second.
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            sounds: Vec::new(),
            voices: Vec::new(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Adds a sound, converted to the mixer's rate (linear interpolation)
    /// and scaled by `volume` (1 as recorded), and returns its index for
    /// [`play`](Self::play).
    pub fn add(&mut self, sound: &SoundData, volume: f32) -> usize {
        let frames = sound.frames();
        let step = f64::from(sound.rate) / f64::from(self.rate);
        let len = (frames as f64 / step).ceil() as usize;
        let resampled = (0..len)
            .map(|i| {
                let at = i as f64 * step;
                let (index, t) = (at as usize, (at.fract()) as f32);
                let a = sound.stereo(index.min(frames - 1));
                let b = sound.stereo((index + 1).min(frames - 1));
                [0, 1].map(|c| (a[c] + (b[c] - a[c]) * t) * volume)
            })
            .collect();
        self.sounds.push(resampled);
        self.sounds.len() - 1
    }

    /// Starts sound `index` from its beginning, on top of what is playing.
    /// With [`MAX_VOICES`] playing, the oldest stops. An index that was not
    /// added is ignored.
    pub fn play(&mut self, index: usize) {
        if index >= self.sounds.len() {
            return;
        }
        if self.voices.len() >= MAX_VOICES {
            self.voices.remove(0);
        }
        self.voices.push((index, 0));
    }

    /// Fills `out` with the next frames of everything playing, clipped to
    /// `-1..=1`, and forgets sounds that have ended.
    pub fn mix(&mut self, out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        for (index, position) in &mut self.voices {
            let sound = &self.sounds[*index];
            let left = &sound[*position..];
            for (o, s) in out.iter_mut().zip(left) {
                o[0] += s[0];
                o[1] += s[1];
            }
            *position += left.len().min(out.len());
        }
        let sounds = &self.sounds;
        self.voices.retain(|&(i, p)| p < sounds[i].len());
        for o in out {
            *o = o.map(|s| s.clamp(-1.0, 1.0));
        }
    }

    /// Sounds playing now.
    pub fn voices(&self) -> usize {
        self.voices.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file with a `fmt ` chunk of `tag`, `channels`, `rate` and
    /// `bits`, an unrelated chunk of odd size, then `data`.
    fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut fmt = Vec::new();
        let block = channels * bits / 8;
        fmt.extend(tag.to_le_bytes());
        fmt.extend(channels.to_le_bytes());
        fmt.extend(rate.to_le_bytes());
        fmt.extend((rate * u32::from(block)).to_le_bytes());
        fmt.extend(block.to_le_bytes());
        fmt.extend(bits.to_le_bytes());
        let mut body = b"WAVE".to_vec();
        for (id, chunk) in [(b"fmt ", &fmt[..]), (b"LIST", b"abc"), (b"data", data)] {
            body.extend(id);
            body.extend((chunk.len() as u32).to_le_bytes());
            body.extend(chunk);
            if chunk.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut file = b"RIFF".to_vec();
        file.extend((body.len() as u32).to_le_bytes());
        file.extend(body);
        file
    }

    fn parse(bytes: &[u8]) -> Result<SoundData, String> {
        SoundData::parse_wav("hit", "assets/sounds/hit.wav", bytes).map_err(|d| {
            assert_eq!(d.code, Code::BAD_ASSET);
            d.message
        })
    }

    #[test]
    fn reads_every_supported_sample_format() {
        let s16: Vec<u8> = [0i16, 16_384, -32_768, 32_767]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let sound = parse(&wav(1, 2, 22_050, 16, &s16)).unwrap();
        assert_eq!(
            (sound.rate(), sound.channels(), sound.frames()),
            (22_050, 2, 2)
        );
        assert_eq!(sound.samples(), [0.0, 0.5, -1.0, 32_767.0 / 32_768.0]);
        assert_eq!(sound.name(), "hit");

        let u8s = parse(&wav(1, 1, 8_000, 8, &[128, 192, 0])).unwrap();
        assert_eq!(u8s.samples(), [0.0, 0.5, -1.0]);

        let s24 = parse(&wav(1, 1, 48_000, 24, &[0, 0, 0x40, 0, 0, 0x80])).unwrap();
        assert_eq!(s24.samples(), [0.5, -1.0]);

        let s32: Vec<u8> = [i32::MIN, 1 << 30]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        assert_eq!(
            parse(&wav(1, 1, 44_100, 32, &s32)).unwrap().samples(),
            [-1.0, 0.5]
        );

        let f32s: Vec<u8> = [0.25f32, -2.0, f32::NAN]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let float = parse(&wav(3, 1, 44_100, 32, &f32s)).unwrap();
        assert_eq!(float.samples(), [0.25, -1.0, 0.0]);
        assert_eq!(float.duration_ms(), 0);
    }

    #[test]
    fn reads_extensible_headers() {
        let mut file = wav(0xFFFE, 1, 8_000, 16, &[0, 0x40]);
        // Grow `fmt ` to 40 bytes with the PCM sub-format at offset 24.
        let mut fmt = file[20..36].to_vec();
        fmt.extend([22, 0, 16, 0, 4, 0, 0, 0, 1, 0]);
        fmt.resize(40, 0);
        file.splice(16..36, [40u32.to_le_bytes().to_vec(), fmt].concat());
        let size = (file.len() - 8) as u32;
        file[4..8].copy_from_slice(&size.to_le_bytes());
        assert_eq!(parse(&file).unwrap().samples(), [0.5]);
    }

    #[test]
    fn refuses_what_it_cannot_play_naming_the_file() {
        let cases: [(Vec<u8>, &str); 9] = [
            (b"OggS....".to_vec(), "not a WAV file"),
            (wav(2, 1, 8_000, 4, &[0; 4]), "compressed WAV (format 2)"),
            (wav(1, 1, 8_000, 12, &[0; 4]), "12-bit PCM samples"),
            (wav(3, 1, 8_000, 64, &[0; 8]), "64-bit float samples"),
            (wav(1, 6, 8_000, 16, &[0; 12]), "6 channels"),
            (wav(1, 1, 4_000, 16, &[0; 2]), "4000 Hz"),
            (
                wav(1, 2, 8_000, 16, &[0; 6]),
                "not a whole number of 4-byte frames",
            ),
            (wav(1, 1, 8_000, 16, &[]), "no samples"),
            (wav(1, 1, 8_000, 16, &[0; 4])[..44].to_vec(), "only"),
        ];
        for (file, expected) in cases {
            let message = parse(&file).unwrap_err();
            assert!(message.starts_with("assets/sounds/hit.wav: "), "{message}");
            assert!(message.contains(expected), "{message:?} lacks {expected:?}");
        }
        let mut no_data = wav(1, 1, 8_000, 16, &[0; 2]);
        no_data.truncate(no_data.len() - 10);
        let size = (no_data.len() - 8) as u32;
        no_data[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(parse(&no_data).unwrap_err().contains("no \"data\" chunk"));
    }

    #[test]
    fn mixer_resamples_adds_and_clips() {
        let ramp = SoundData::new("ramp", 8_000, 1, vec![0.0, 0.4, 0.8]);
        let stereo = SoundData::new("lr", 16_000, 2, vec![0.9, -0.9, 0.9, -0.9]);
        let mut mixer = Mixer::new(16_000);
        let (ramp, lr) = (mixer.add(&ramp, 1.0), mixer.add(&stereo, 1.0));
        mixer.play(ramp);
        let mut out = [[9.0; 2]; 8];
        mixer.mix(&mut out[..3]);
        let left: Vec<f32> = out[..3].iter().map(|f| f[0]).collect();
        assert!(
            left.iter()
                .zip([0.0, 0.2, 0.4])
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        mixer.play(lr);
        mixer.mix(&mut out);
        assert!(
            (out[0][0] - 1.0).abs() < 1e-6,
            "0.6 + 0.9 clipped: {:?}",
            out[0]
        );
        assert!((out[0][1] + 0.3).abs() < 1e-6, "0.6 - 0.9: {:?}", out[0]);
        assert_eq!(out[3], [0.0; 2], "both ended");
        assert_eq!(mixer.voices(), 0);
        mixer.play(99);
        assert_eq!(mixer.voices(), 0);
    }

    #[test]
    fn mixer_stops_the_oldest_voice_when_full() {
        let mut mixer = Mixer::new(8_000);
        let long = mixer.add(&SoundData::new("a", 8_000, 1, vec![0.01; 100]), 1.0);
        for _ in 0..MAX_VOICES + 5 {
            mixer.play(long);
        }
        assert_eq!(mixer.voices(), MAX_VOICES);
        let mut out = [[0.0; 2]; 1];
        mixer.mix(&mut out);
        assert!((out[0][0] - 0.01 * MAX_VOICES as f32).abs() < 1e-5);
    }

    #[test]
    fn sound_names_are_checked() {
        assert!(Sounds::new(&["shot", "hit"]).is_ok());
        for (names, expected) in [
            (&["shot", "shot"][..], "declared twice"),
            (&["boss warning"], "invalid sound name"),
            (&["a.b"], "invalid"),
            (&[""], "invalid"),
        ] {
            let err = Sounds::new(names).unwrap_err();
            assert_eq!(err.code(), Code::BAD_SOUND_NAME);
            assert!(err.to_string().contains(expected), "{err}");
        }
        let err = Sounds::new(&["shot", "hit"])
            .unwrap()
            .get("shoot")
            .unwrap_err();
        assert_eq!(err.code(), Code::UNKNOWN_SOUND);
        assert_eq!(
            err.to_string(),
            "unknown sound \"shoot\"; did you mean \"shot\"? (declared: shot, hit)"
        );
    }
}
