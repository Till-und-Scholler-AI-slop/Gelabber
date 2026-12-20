//! The video of a file, outside any call: the decoders a call uses, VP8, VP9
//! and AV1 of the core and H264 only through the system (GStreamer on Linux,
//! Media Foundation on Windows).

use std::{
    ffi::{CStr, c_int, c_void},
    ptr::NonNull,
};

use crate::{
    Error, Result, VideoSink, VideoSinkLimits, check, ffi, last_error, video_sink_trampoline,
};

/// A video codec a file can carry and the core can decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    Vp8,
    Vp9,
    H264,
    Av1,
}

impl VideoCodec {
    fn name(self) -> &'static CStr {
        match self {
            Self::Vp8 => c"VP8",
            Self::Vp9 => c"VP9",
            Self::H264 => c"H264",
            Self::Av1 => c"AV1",
        }
    }
}

/// Decodes one video stream of a file. No [`crate::Engine`] needed.
///
/// Pictures come out in display order, on the thread that called
/// [`VideoDecoder::decode`], during the call, or on a thread of the
/// decoder's own (GStreamer), and possibly only after later units (a
/// decoder's delay, H264's B-frames). Nothing pushes the last of those out
/// at the end of a stream. Once the decoder is dropped, its sink is not
/// called again.
pub struct VideoDecoder {
    raw: NonNull<ffi::gm_video_decoder>,
    // Double box: the native side holds a thin pointer to the inner box.
    // Dropped after `raw` is freed, which ends every call into it.
    _sink: Box<VideoSink>,
}
// SAFETY: the native decoder is used by one thread at a time, which `&mut
// self` and `Drop` ensure; on Windows not from the UI thread, see `new`.
unsafe impl Send for VideoDecoder {}

impl Drop for VideoDecoder {
    fn drop(&mut self) {
        // SAFETY: the only owner; returns once the sink is not called again.
        unsafe { ffi::gm_video_decoder_free(self.raw.as_ptr()) }
    }
}

impl VideoDecoder {
    /// Fails when this system has no decoder for `codec` (H264 without a
    /// GStreamer element or a Media Foundation decoder). Pictures go to
    /// `sink` as for a consumer's sink, scaled down to `limits`; `sink` holds
    /// up the decoder, so it copies what it needs and returns. On Windows
    /// create and use it off the UI thread: Media Foundation joins the
    /// thread to COM's multithreaded apartment.
    pub fn new(codec: VideoCodec, limits: VideoSinkLimits, sink: VideoSink) -> Result<Self> {
        let limits = limits.raw()?;
        let mut sink = Box::new(sink);
        let user = &mut *sink as *mut VideoSink as *mut c_void;
        // SAFETY: valid name and limits; `user` is the boxed sink, which
        // outlives the decoder (see `_sink`).
        let raw = unsafe {
            ffi::gm_video_decoder_new(
                codec.name().as_ptr(),
                &limits,
                Some(video_sink_trampoline),
                user,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or_else(last_error)?,
            _sink: sink,
        })
    }

    /// One access unit: H264 in Annex B with SPS and PPS in front of each
    /// keyframe, a VP8 frame, a VP9 frame or superframe, an AV1 temporal
    /// unit. `keyframe` marks a unit that decodes on its own.
    ///
    /// Each picture carries the `timestamp_us` of a unit as
    /// [`crate::VideoFrame::timestamp_us`]: every unit's comes back once,
    /// except for a unit that is never shown (a VP8 alt-ref frame), but not
    /// always with that unit's picture (GStreamer hands out the oldest one in
    /// flight). Waits up to a second while 17 units have yielded no picture.
    ///
    /// An error means the decoder refused the unit: it then starts afresh
    /// and refuses every unit up to the next keyframe, as before the first
    /// one. A broken unit may also pass and yield a broken picture.
    pub fn decode(&mut self, data: &[u8], timestamp_us: i64, keyframe: bool) -> Result<()> {
        if data.is_empty() {
            return Err(Error::Invalid("empty video unit"));
        }
        // SAFETY: live decoder; `data` is as long as stated.
        check(unsafe {
            ffi::gm_video_decoder_decode(
                self.raw.as_ptr(),
                data.as_ptr(),
                data.len(),
                timestamp_us,
                c_int::from(keyframe),
            )
        })
    }
}
