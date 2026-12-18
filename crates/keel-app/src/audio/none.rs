//! No audio output on this platform yet.

use crate::sound::LoadedSound;

pub(crate) enum Output {}

pub(crate) fn open(_: &[LoadedSound]) -> Result<Output, String> {
    Err("no audio output on this platform yet".into())
}

impl Output {
    pub(crate) fn play(&mut self, _: usize) {
        match *self {}
    }

    pub(crate) fn resume(&self) {
        match *self {}
    }

    pub(crate) fn describe(&self) -> String {
        match *self {}
    }
}
