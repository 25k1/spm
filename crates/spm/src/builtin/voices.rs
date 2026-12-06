use super::Pace;
use super::renderer::VoiceSetup;
use crate::bytes::ByteReader;
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::settings::Settings;
use crate::synthesis::Preset;
use crate::synthesis::levels::{LEVEL_COUNT, level, speed, tune};
use crate::synthesis::records::{BUILTIN_VOICES, VOICE_RECORDS, VoiceRecord};

#[derive(Debug, Clone, Copy)]
struct Register {
    bank: i32,
    high: i32,
    low: i32,
}

const PERSONAS: [Register; 7] = [
    Register { bank: 0, high: 0, low: 0 },
    Register { bank: 0, high: 0, low: 0 },
    Register { bank: 1, high: 0, low: 0 },
    Register { bank: 0, high: 0, low: 1 },
    Register { bank: 1, high: 0, low: 1 },
    Register { bank: 0, high: 1, low: 0 },
    Register { bank: 1, high: 1, low: 0 },
];

#[derive(Debug, Clone)]
pub(super) struct VoiceTables {
    voices: [VoiceRecord; BUILTIN_VOICES],
    melody_digits: [u8; 10],
    default_tune: u16,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct VoiceState {
    pub(super) setup: VoiceSetup,
    pub(super) pace: Pace,
}

impl VoiceTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let mut r = ByteReader::new(pack.bytes(VOICE_RECORDS)?);
        let voices = VoiceRecord::read_all(&mut r)?;
        let mut melody_digits = [0; 10];
        for d in &mut melody_digits {
            *d = r.u8()?;
        }
        Ok(Self { voices, melody_digits, default_tune: r.u16()? })
    }

    fn melody_ratio(&self, k: i32) -> i32 {
        (i32::from(self.melody_digits[super::index(k)]) - i32::from(b'0')) * 10
    }

    fn apply_melody(&self, state: &mut VoiceState, k: i32) {
        if k >= LEVEL_COUNT {
            return;
        }
        let r = self.melody_ratio(k);
        state.setup.melody_numerator = super::low16(r);
        state.setup.melody_denominator = super::low16(r - 1);
    }

    fn base(&self, voice: usize) -> VoiceState {
        let rec = self.voices[voice];
        let mut persona = i32::from(rec.persona) + 1;
        if !(1..=6).contains(&persona) {
            persona = 1;
        }
        let reg = PERSONAS[super::index(persona)];
        let mut s = VoiceState::default();
        s.setup.bank = reg.bank;
        s.setup.register_high = reg.high;
        s.setup.register_low = reg.low;
        s.setup.timbre = i32::from(rec.timbre);
        s.setup.tune = self.default_tune;
        s.pace.speed = i32::from(rec.speed);
        if rec.melody != 0 || rec.ratio_numerator == 0 {
            self.apply_melody(&mut s, i32::from(rec.melody));
        } else {
            s.setup.melody_numerator = u16::from(rec.ratio_numerator);
            s.setup.melody_denominator = u16::from(rec.ratio_denominator);
        }
        s
    }

    pub(super) fn select(&self, voice: usize, settings: &Settings) -> VoiceState {
        let mut s = self.base(voice);
        if let Some(timbre) = settings.timbre {
            s.setup.timbre = level(timbre);
        }
        if let Some(v) = settings.speed {
            s.pace.speed = speed(v);
        }
        s.pace.pauses = settings.pauses;
        if let Some(v) = settings.tune {
            s.setup.tune = super::low16(tune(v));
        }
        if let Some(v) = settings.melody {
            self.apply_melody(&mut s, level(v));
        }
        s
    }

    pub(super) fn preset(&self, voice: usize) -> Preset {
        let s = self.base(voice);
        let melody = (0..LEVEL_COUNT).find(|&n| self.melody_ratio(n) == i32::from(s.setup.melody_numerator));
        Preset { speed: s.pace.speed, timbre: s.setup.timbre, melody }
    }
}
