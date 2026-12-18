//! Linux audio: ALSA's `default` device (PipeWire and PulseAudio provide
//! it too), fed by a [`Mixer`] on its own thread. libasound is loaded when
//! the game opens audio, so building needs no system packages and a
//! machine without ALSA runs silently.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;

use keel_core::Mixer;

use crate::sound::LoadedSound;

const RATE: u32 = 48_000;
/// Frames mixed and written at a time (5.3 ms).
const PERIOD: usize = 256;
/// How far ahead ALSA buffers: the delay before a sound is heard.
const LATENCY_US: c_uint = 50_000;
const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;

type Pcm = *mut c_void;

/// The few libasound functions Keel calls, as declared in alsa-lib's
/// `<alsa/pcm.h>` and `<alsa/error.h>`.
struct Alsa {
    open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(Pcm, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    close: unsafe extern "C" fn(Pcm) -> c_int,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    // Last, so the function pointers above never outlive it.
    _library: libloading::Library,
}

impl Alsa {
    fn load() -> Result<Self, String> {
        // SAFETY: loading libasound runs no initialisers with
        // preconditions, and each symbol is given its C signature.
        unsafe {
            let library = libloading::Library::new("libasound.so.2")
                .map_err(|err| format!("could not load ALSA (libasound.so.2): {err}"))?;
            let missing = |err: libloading::Error| format!("libasound.so.2 is incomplete: {err}");
            let open = *library.get(b"snd_pcm_open\0").map_err(missing)?;
            let set_params = *library.get(b"snd_pcm_set_params\0").map_err(missing)?;
            let writei = *library.get(b"snd_pcm_writei\0").map_err(missing)?;
            let recover = *library.get(b"snd_pcm_recover\0").map_err(missing)?;
            let close = *library.get(b"snd_pcm_close\0").map_err(missing)?;
            let strerror = *library.get(b"snd_strerror\0").map_err(missing)?;
            Ok(Self {
                open,
                set_params,
                writei,
                recover,
                close,
                strerror,
                _library: library,
            })
        }
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: snd_strerror returns a static string for any code.
        unsafe { CStr::from_ptr((self.strerror)(code)) }
            .to_string_lossy()
            .into_owned()
    }
}

/// An open playback device; closed when dropped.
struct Device {
    alsa: Alsa,
    pcm: Pcm,
}

// SAFETY: the handle is used by one thread at a time: created on the
// runner's thread, then moved to the audio thread.
unsafe impl Send for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: `pcm` was opened by snd_pcm_open and is closed once.
        unsafe { (self.alsa.close)(self.pcm) };
    }
}

impl Device {
    /// Mixes and writes until the runner hangs up or the device fails.
    fn run(self, mut mixer: Mixer, plays: Receiver<usize>) {
        let mut mixed = [[0.0f32; 2]; PERIOD];
        let mut samples = [0i16; PERIOD * 2];
        loop {
            loop {
                match plays.try_recv() {
                    Ok(index) => mixer.play(index),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            mixer.mix(&mut mixed);
            for (out, s) in samples.iter_mut().zip(mixed.as_flattened()) {
                *out = (s * f32::from(i16::MAX)) as i16;
            }
            let mut written = 0;
            while written < PERIOD {
                let rest = &samples[written * 2..];
                // SAFETY: `rest` holds PERIOD - written stereo frames, and
                // writei blocks until it has copied them (or fails).
                let n = unsafe {
                    (self.alsa.writei)(self.pcm, rest.as_ptr().cast(), (PERIOD - written) as _)
                };
                if n < 0 {
                    // An underrun or a suspended device; give up if it
                    // cannot be recovered.
                    let code = c_int::try_from(n).unwrap_or(c_int::MIN);
                    // SAFETY: `pcm` is open.
                    if unsafe { (self.alsa.recover)(self.pcm, code, 1) } < 0 {
                        return;
                    }
                } else {
                    written += n as usize;
                }
            }
        }
    }
}

/// Plays sounds on ALSA's default device until dropped.
pub(crate) struct Output {
    plays: Option<Sender<usize>>,
    thread: Option<JoinHandle<()>>,
}

pub(crate) fn open(sounds: &[LoadedSound]) -> Result<Output, String> {
    let alsa = Alsa::load()?;
    let mut pcm: Pcm = std::ptr::null_mut();
    // SAFETY: a valid out pointer and a NUL-terminated device name.
    let err = unsafe { (alsa.open)(&mut pcm, c"default".as_ptr(), SND_PCM_STREAM_PLAYBACK, 0) };
    if err < 0 {
        return Err(format!(
            "could not open the ALSA device \"default\": {}",
            alsa.error(err)
        ));
    }
    let device = Device { alsa, pcm };
    // SAFETY: `pcm` is open. ALSA converts the rate if the device needs it.
    let err = unsafe {
        (device.alsa.set_params)(
            pcm,
            SND_PCM_FORMAT_S16_LE,
            SND_PCM_ACCESS_RW_INTERLEAVED,
            2,
            RATE,
            1,
            LATENCY_US,
        )
    };
    if err < 0 {
        return Err(format!(
            "the ALSA device \"default\" refused 16-bit stereo at {RATE} Hz: {}",
            device.alsa.error(err)
        ));
    }
    let mut mixer = Mixer::new(RATE);
    for sound in sounds {
        mixer.add(&sound.data, sound.volume);
    }
    let (plays, received) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("keel audio".into())
        .spawn(move || device.run(mixer, received))
        .map_err(|err| format!("could not start the audio thread: {err}"))?;
    Ok(Output {
        plays: Some(plays),
        thread: Some(thread),
    })
}

impl Output {
    pub(crate) fn play(&mut self, index: usize) {
        if let Some(plays) = &self.plays {
            // Fails only if the device failed; the game goes on silently.
            let _ = plays.send(index);
        }
    }

    pub(crate) fn resume(&self) {}

    pub(crate) fn describe(&self) -> String {
        let running = self.thread.as_ref().is_some_and(|t| !t.is_finished());
        if running {
            format!("alsa default, {RATE} Hz")
        } else {
            "off: the ALSA device failed while playing".into()
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // Hanging up stops the thread after the period it is writing.
        self.plays = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
