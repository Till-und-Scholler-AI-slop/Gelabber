//! The volumes other programs play at (GEL-263): PipeWire's playback streams
//! on Linux, the audio sessions on Windows.

use serde_json::Value;
use std::ptr::NonNull;

use crate::{Result, cstring, ffi, last_error, owned_json};

/// More channels than any layout PipeWire knows.
const MAX_CHANNELS: usize = 64;

/// One stream of another program.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramStream {
    pub id: String,
    /// The ids a Live's sound can choose it by ([`crate::Engine::audio_apps`]),
    /// the program's own first.
    pub apps: Vec<String>,
    /// What the system keeps the volume under for the next stream; not one
    /// per program.
    pub kept_as: String,
    /// Linear, one per channel; Windows has one for all of them.
    pub volumes: Vec<f32>,
}

/// Reads and sets other programs' volumes, without an engine. This process
/// and those it started are not among them. On Windows for a thread without
/// a COM apartment of its own.
pub struct ProgramVolumes(NonNull<ffi::gm_programs>);
// SAFETY: the native side may be used from any one thread at a time; not
// being `Sync` keeps it to one.
unsafe impl Send for ProgramVolumes {}
impl Drop for ProgramVolumes {
    fn drop(&mut self) {
        // SAFETY: owned handle.
        unsafe { ffi::gm_programs_free(self.0.as_ptr()) }
    }
}

impl ProgramVolumes {
    /// Fails where the sound server is not there to ask (Linux: PipeWire).
    pub fn open() -> Result<Self> {
        // SAFETY: no arguments; null means failure.
        let ptr = unsafe { ffi::gm_programs_open() };
        NonNull::new(ptr).map(Self).ok_or_else(last_error)
    }

    /// Every stream whose volume may be changed. Fails once the sound server
    /// is gone; another [`Self::open`] finds a new one.
    pub fn list(&self) -> Result<Vec<ProgramStream>> {
        // SAFETY: live handle; the result is a malloc'ed string or null.
        let listed = owned_json(unsafe { ffi::gm_programs_list(self.0.as_ptr()) })?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let items = |v: &Value| v.as_array().cloned().unwrap_or_default();
        Ok(items(&listed)
            .iter()
            .map(|stream| ProgramStream {
                id: text(&stream["id"]),
                apps: items(&stream["apps"]).iter().map(text).collect(),
                kept_as: text(&stream["keptAs"]),
                volumes: items(&stream["volumes"])
                    .iter()
                    .map(|v| v.as_f64().unwrap_or_default() as f32)
                    .collect(),
            })
            .collect())
    }

    /// The volumes of a listed stream now; `None` once it is gone.
    pub fn volumes(&self, id: &str) -> Option<Vec<f32>> {
        let id = cstring(id).ok()?;
        let mut volumes = [0f32; MAX_CHANNELS];
        // SAFETY: live handle, NUL-terminated id, a buffer of the size given.
        let count = unsafe {
            ffi::gm_programs_volumes(
                self.0.as_ptr(),
                id.as_ptr(),
                volumes.as_mut_ptr(),
                MAX_CHANNELS as i32,
            )
        };
        (count > 0).then(|| volumes[..count as usize].to_vec())
    }

    /// Whether the system took the volumes; PipeWire applies them a moment
    /// later. Windows takes them also for a stream that left between the
    /// last two lists, for the program's next one.
    pub fn set(&self, id: &str, volumes: &[f32]) -> bool {
        let Ok(id) = cstring(id) else { return false };
        // SAFETY: live handle, NUL-terminated id, a buffer of the size given.
        let set = unsafe {
            ffi::gm_programs_set(
                self.0.as_ptr(),
                id.as_ptr(),
                volumes.as_ptr(),
                volumes.len() as i32,
            )
        };
        set == 1
    }
}
