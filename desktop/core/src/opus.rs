//! Opus at 48 kHz with the libopus inside libwebrtc: what voice messages are
//! recorded with, and how Opus files play.

use std::{ffi::c_int, ptr::NonNull};

use crate::{Error, Result, check, ffi, last_error};

/// The most samples per channel one packet holds (120 ms).
pub const MAX_FRAME: usize = 5760;
/// Room for any packet of one frame, as libopus recommends it.
const MAX_PACKET: usize = 4000;

/// A mono encoder for speech.
pub struct OpusEncoder {
    raw: NonNull<ffi::gm_opus_encoder>,
    packet: Vec<u8>,
}
// SAFETY: the encoder is plain memory without ties to a thread; `&mut self`
// keeps it to one call at a time.
unsafe impl Send for OpusEncoder {}

impl Drop for OpusEncoder {
    fn drop(&mut self) {
        // SAFETY: the only owner.
        unsafe { ffi::gm_opus_encoder_free(self.raw.as_ptr()) }
    }
}

impl OpusEncoder {
    /// `bitrate` in bits per second.
    pub fn new(bitrate: i32) -> Result<Self> {
        // SAFETY: plain value call; null means failure.
        let raw = NonNull::new(unsafe { ffi::gm_opus_encoder_new(bitrate) });
        Ok(Self {
            raw: raw.ok_or_else(last_error)?,
            packet: vec![0; MAX_PACKET],
        })
    }

    /// Samples a decoder has to drop at the start: a file's pre-skip.
    pub fn lookahead(&mut self) -> Result<u16> {
        // SAFETY: live encoder.
        let samples = unsafe { ffi::gm_opus_encoder_lookahead(self.raw.as_ptr()) };
        check(samples)?;
        u16::try_from(samples).map_err(|_| Error::Invalid("Opus lookahead"))
    }

    /// One frame of a length Opus has (960 samples are 20 ms) as a packet.
    pub fn encode(&mut self, samples: &[f32]) -> Result<&[u8]> {
        let count = c_int::try_from(samples.len()).map_err(|_| Error::Invalid("Opus frame"))?;
        // SAFETY: live encoder; both buffers are as long as stated.
        let length = unsafe {
            ffi::gm_opus_encode(
                self.raw.as_ptr(),
                samples.as_ptr(),
                count,
                self.packet.as_mut_ptr(),
                MAX_PACKET as c_int,
            )
        };
        check(length)?;
        Ok(&self.packet[..length as usize])
    }
}

/// A decoder for mono or stereo output, whatever the packets hold.
pub struct OpusDecoder {
    raw: NonNull<ffi::gm_opus_decoder>,
    channels: usize,
    samples: Vec<f32>,
}
// SAFETY: see OpusEncoder.
unsafe impl Send for OpusDecoder {}

impl Drop for OpusDecoder {
    fn drop(&mut self) {
        // SAFETY: the only owner.
        unsafe { ffi::gm_opus_decoder_free(self.raw.as_ptr()) }
    }
}

impl OpusDecoder {
    /// `channels`: 1 or 2.
    pub fn new(channels: u8) -> Result<Self> {
        // SAFETY: plain value call; null means failure.
        let raw = NonNull::new(unsafe { ffi::gm_opus_decoder_new(channels.into()) });
        Ok(Self {
            raw: raw.ok_or_else(last_error)?,
            channels: channels.into(),
            samples: vec![0.0; MAX_FRAME * usize::from(channels)],
        })
    }

    /// One packet's samples, interleaved.
    pub fn decode(&mut self, packet: &[u8]) -> Result<&[f32]> {
        // libopus takes an empty packet for a lost one.
        if packet.is_empty() {
            return Err(Error::Invalid("empty Opus packet"));
        }
        let size = c_int::try_from(packet.len()).map_err(|_| Error::Invalid("Opus packet"))?;
        // SAFETY: live decoder; the packet is `size` long and `samples` has
        // MAX_FRAME samples for each channel.
        let count = unsafe {
            ffi::gm_opus_decode(
                self.raw.as_ptr(),
                packet.as_ptr(),
                size,
                self.samples.as_mut_ptr(),
                MAX_FRAME as c_int,
            )
        };
        check(count)?;
        Ok(&self.samples[..count as usize * self.channels])
    }

    /// Forgets the packets so far, for a jump to another place.
    pub fn reset(&mut self) -> Result<()> {
        // SAFETY: live decoder.
        check(unsafe { ffi::gm_opus_decoder_reset(self.raw.as_ptr()) })
    }
}
