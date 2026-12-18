//! Browser audio: one Web Audio buffer per sound, each played through a
//! gain node that sets its volume. Browsers keep a new audio context
//! suspended until the player presses a key or touches the page, so the
//! runner calls [`Output::resume`] on input; sounds played before that are
//! dropped rather than heard late.

use web_sys::{AudioBuffer, AudioContext, AudioContextState, GainNode};

use crate::sound::LoadedSound;

pub(crate) struct Output {
    context: AudioContext,
    sounds: Vec<(AudioBuffer, GainNode)>,
}

fn js(err: wasm_bindgen::JsValue) -> String {
    format!("Web Audio failed: {err:?}")
}

pub(crate) fn open(sounds: &[LoadedSound]) -> Result<Output, String> {
    let context = AudioContext::new().map_err(js)?;
    let destination = context.destination();
    let sounds = sounds
        .iter()
        .map(|sound| {
            let data = &sound.data;
            let channels = u32::from(data.channels());
            let frames = u32::try_from(data.frames()).map_err(|_| "sound too long".to_string())?;
            let buffer = context
                .create_buffer(channels, frames, data.rate() as f32)
                .map_err(js)?;
            for channel in 0..data.channels() {
                let samples: Vec<f32> = data
                    .samples()
                    .iter()
                    .skip(usize::from(channel))
                    .step_by(usize::from(data.channels()))
                    .copied()
                    .collect();
                buffer
                    .copy_to_channel(&samples, i32::from(channel))
                    .map_err(js)?;
            }
            let gain = context.create_gain().map_err(js)?;
            gain.gain().set_value(sound.volume);
            gain.connect_with_audio_node(&destination).map_err(js)?;
            Ok((buffer, gain))
        })
        .collect::<Result<_, String>>()?;
    Ok(Output { context, sounds })
}

impl Output {
    pub(crate) fn play(&mut self, index: usize) {
        let Some((buffer, gain)) = self.sounds.get(index) else {
            return;
        };
        if self.context.state() != AudioContextState::Running {
            return;
        }
        // A source plays once; the browser frees it when it ends.
        if let Ok(source) = self.context.create_buffer_source() {
            source.set_buffer(Some(buffer));
            if source.connect_with_audio_node(gain).is_ok() {
                let _ = source.start();
            }
        }
    }

    pub(crate) fn resume(&self) {
        if self.context.state() == AudioContextState::Suspended {
            let _ = self.context.resume();
        }
    }

    pub(crate) fn describe(&self) -> String {
        let rate = self.context.sample_rate();
        match self.context.state() {
            AudioContextState::Running => format!("web audio, {rate} Hz"),
            AudioContextState::Suspended => {
                format!("web audio, {rate} Hz, suspended until the player presses a key or taps")
            }
            _ => "off: the audio context was closed".into(),
        }
    }
}
