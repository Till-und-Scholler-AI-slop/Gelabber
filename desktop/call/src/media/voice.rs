//! The media core's side of voice messages: the microphone as the person
//! set it up for calls, and Opus.

use std::sync::{Arc, Weak};

use gelabber_media_core::opus;

use super::{MonitorUser, logic, monitor, prepare_microphone, select_input};
use crate::Inner;
use crate::audio_file::OpusDecoder;
use crate::recorder::{CaptureSink, Encoder, Microphone};

/// Bits per second, enough for a voice to sound as it does in a call.
const BITRATE: i32 = 48_000;

pub(crate) struct EngineMicrophone(Weak<Inner>);

impl EngineMicrophone {
    pub(crate) fn new(inner: &Arc<Inner>) -> Self {
        Self(Arc::downgrade(inner))
    }
}

/// Why the microphone did not open, as the app says it elsewhere.
fn refusal(error: impl std::fmt::Display) -> String {
    let error = error.to_string();
    tracing::warn!("no microphone for a voice message: {error}");
    if logic::mic_refused(&error) {
        gelabber_i18n::voice::mic_blocked_system()
    } else {
        gelabber_i18n::voice::mic_not_found()
    }
    .to_owned()
}

impl Microphone for EngineMicrophone {
    fn encoder(&self) -> Result<Box<dyn Encoder>, String> {
        let mut encoder = opus::OpusEncoder::new(BITRATE).map_err(refusal)?;
        let lookahead = encoder.lookahead().map_err(refusal)?;
        Ok(Box::new(VoiceEncoder { encoder, lookahead }))
    }

    fn open(&self, sink: CaptureSink) -> Result<(), String> {
        let inner = self.0.upgrade().ok_or_else(String::new)?;
        let engine = inner.media.engine().map_err(refusal)?;
        let settings = inner.settings();
        prepare_microphone(&engine, &settings);
        if !crate::fake_media() {
            select_input(&engine, &settings.input).map_err(refusal)?;
        }
        engine.set_capture_sink(Some(sink)).map_err(refusal)?;
        let options = logic::microphone_options(
            settings.processing_mode,
            settings.echo_cancellation,
            settings.noise_suppression,
            settings.auto_gain_control,
            settings.input_gain,
            settings.gate_options(),
        );
        monitor(
            &inner.media,
            &engine,
            MonitorUser::Recording,
            Some(&options),
        )
        .map_err(refusal)
    }

    fn close(&self) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let engine = inner.media.engine.lock().clone();
        if let Some(engine) = engine {
            let _ = engine.set_capture_sink(None);
            let _ = monitor(&inner.media, &engine, MonitorUser::Recording, None);
        }
        // Off the recorder's thread, which the last reference would join.
        crate::release_elsewhere(inner);
    }
}

struct VoiceEncoder {
    encoder: opus::OpusEncoder,
    lookahead: u16,
}

impl Encoder for VoiceEncoder {
    fn lookahead(&self) -> u16 {
        self.lookahead
    }

    fn encode(&mut self, frame: &[f32]) -> Option<Vec<u8>> {
        match self.encoder.encode(frame) {
            Ok(packet) => Some(packet.to_vec()),
            Err(error) => {
                tracing::warn!("a voice message's frame did not encode: {error}");
                None
            }
        }
    }
}

impl OpusDecoder for opus::OpusDecoder {
    fn decode(&mut self, packet: &[u8]) -> Option<&[f32]> {
        Self::decode(self, packet).ok()
    }
}

pub(crate) fn opus_decoder(channels: u8) -> Option<Box<dyn OpusDecoder>> {
    let decoder = opus::OpusDecoder::new(channels).ok()?;
    Some(Box::new(decoder))
}
