//! Sound files: a WAV embedded with [`sound!`](crate::sound!), loaded with
//! [`Context::add_sound`] under the name the simulation plays it by.

use keel_core::{Code, Diagnostic, SoundData};

#[cfg(doc)]
use crate::Context;

/// A sound file embedded in the game, made by [`sound!`](crate::sound!).
#[derive(Clone, Copy, Debug)]
pub struct SoundFile {
    /// The file's stem, which is the sound's name: `shot` for `shot.wav`.
    pub name: &'static str,
    /// Its directory relative to the package, for messages.
    pub dir: &'static str,
    pub wav: &'static [u8],
    /// How loud it plays, 1 as recorded. See [`volume`](Self::volume).
    pub volume: f32,
}

/// Embeds the sound `NAME.wav` from the package's `assets/sounds/` (or the
/// directory given second) as a [`SoundFile`], for [`Context::add_sound`].
/// The name is the one the simulation plays (`tick.play("shot")`):
///
/// ```ignore
/// ctx.add_sound(keel_app::sound!("hit"))?;                     // assets/sounds/hit.wav
/// ctx.add_sound(keel_app::sound!("shot").volume(0.4))?;        // quieter
/// ctx.add_sound(keel_app::sound!("dawn", "audio/out"))?;       // audio/out/dawn.wav
/// ```
///
/// A missing file is a compile error.
#[macro_export]
macro_rules! sound {
    ($name:literal) => {
        $crate::sound!($name, "assets/sounds")
    };
    ($name:literal, $dir:literal) => {
        $crate::SoundFile {
            name: $name,
            dir: $dir,
            wav: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/",
                $dir,
                "/",
                $name,
                ".wav"
            )),
            volume: 1.0,
        }
    };
}

impl SoundFile {
    /// Plays the sound at `volume` times its recorded loudness, e.g. `0.4`
    /// for a shot that repeats often. Negative and non-finite values are
    /// silent; values above 1 may clip.
    pub fn volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// `dir/name.wav`.
    pub fn path(&self) -> String {
        format!("{}/{}.wav", self.dir, self.name)
    }

    /// Reads and checks the WAV file. Failures are [`Code::BAD_ASSET`]
    /// naming the file (see [`SoundData::parse_wav`]).
    pub fn load(&self) -> Result<SoundData, Diagnostic> {
        SoundData::parse_wav(self.name, &self.path(), self.wav)
    }
}

/// A sound the game loaded, ready for audio output.
#[derive(Clone, Debug)]
pub(crate) struct LoadedSound {
    pub(crate) path: String,
    pub(crate) data: SoundData,
    // Unused where there is no audio output yet.
    #[cfg_attr(
        not(any(target_os = "linux", target_arch = "wasm32")),
        allow(dead_code)
    )]
    pub(crate) volume: f32,
}

impl LoadedSound {
    pub(crate) fn load(file: &SoundFile) -> Result<Self, Diagnostic> {
        let volume = if file.volume.is_finite() {
            file.volume.max(0.0)
        } else {
            0.0
        };
        Ok(Self {
            path: file.path(),
            data: file.load()?,
            volume,
        })
    }
}

/// The loaded sounds in the order of `declared` (`Simulation::SOUNDS`), so
/// a sound's index is the one the session reports. A loaded sound the
/// simulation does not declare, or a declared one without a file, is
/// [`Code::UNKNOWN_SOUND`].
pub(crate) fn match_declared(
    declared: &[&str],
    mut loaded: Vec<LoadedSound>,
) -> Result<Vec<LoadedSound>, Diagnostic> {
    if let Some(extra) = loaded.iter().find(|s| !declared.contains(&s.data.name())) {
        let name = extra.data.name();
        let hint = keel_core::diag::suggest(name, declared.iter().copied())
            .map_or_else(String::new, |s| format!("; did you mean {s:?}?"));
        let list = if declared.is_empty() {
            "none".into()
        } else {
            declared.join(", ")
        };
        return Err(Diagnostic::new(
            Code::UNKNOWN_SOUND,
            format!(
                "{}: the simulation declares no sound {name:?}{hint} (Simulation::SOUNDS: \
                 {list}); declare it or rename the file",
                extra.path
            ),
        ));
    }
    declared
        .iter()
        .map(|&name| {
            let i = loaded
                .iter()
                .position(|s| s.data.name() == name)
                .ok_or_else(|| {
                    Diagnostic::new(
                        Code::UNKNOWN_SOUND,
                        format!(
                            "the simulation plays sound {name:?} but the game loads no file \
                             for it: add ctx.add_sound(sound!({name:?}))? to Game::new \
                             (assets/sounds/{name}.wav)"
                        ),
                    )
                })?;
            Ok(loaded.swap_remove(i))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(name: &str) -> LoadedSound {
        LoadedSound {
            path: format!("assets/sounds/{name}.wav"),
            data: SoundData::new(name, 8_000, 1, vec![0.0]),
            volume: 1.0,
        }
    }

    #[test]
    fn sounds_follow_the_declaration_order() {
        let sounds = match_declared(
            &["a", "b", "c"],
            vec![loaded("c"), loaded("a"), loaded("b")],
        )
        .unwrap();
        let names: Vec<_> = sounds.iter().map(|s| s.data.name()).collect();
        assert_eq!(names, ["a", "b", "c"]);
    }

    #[test]
    fn every_declared_sound_needs_a_file_and_every_file_a_declaration() {
        let err =
            match_declared(&["shot", "hit"], vec![loaded("hit"), loaded("shoot")]).unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_SOUND);
        assert_eq!(
            err.message,
            "assets/sounds/shoot.wav: the simulation declares no sound \"shoot\"; did you mean \
             \"shot\"? (Simulation::SOUNDS: shot, hit); declare it or rename the file"
        );
        let err = match_declared(&["shot", "hit"], vec![loaded("hit")]).unwrap_err();
        assert_eq!(err.code, Code::UNKNOWN_SOUND);
        assert!(
            err.message
                .starts_with("the simulation plays sound \"shot\" but the game loads no"),
            "{}",
            err.message
        );
        let err = match_declared(&[], vec![loaded("hit")]).unwrap_err();
        assert!(
            err.message.contains("(Simulation::SOUNDS: none)"),
            "{}",
            err.message
        );
    }
}
