//! The own camera without a call (GEL-170): only this client sees it, and
//! the camera button hands the running capture to the call.
//!
//! [`Media::preview`] says what is wanted; [`follow`] makes it so, one
//! change after the other, so a camera that opens only once is let go of
//! before it opens again.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};

use gelabber_i18n::call as texts;
use gelabber_media_core as core;
use parking_lot::Mutex;

use super::{BACKGROUND_POLL, background_fares, capture_camera, frame_sink, limits, sink_request};
use crate::{CallSettings, CameraPreview, Inner, VideoKey, VideoRequest, logic};

const KEY: VideoKey = VideoKey::CAMERA_PREVIEW;

/// What the capture depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Want {
    device: String,
    profile: String,
    background: String,
}

impl Want {
    fn of(settings: &CallSettings) -> Self {
        Self {
            device: settings.camera.clone(),
            profile: settings.camera_profile.clone(),
            background: settings.camera_background.clone(),
        }
    }
}

struct Running {
    want: Want,
    source: core::Source,
    frames: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct Preview {
    wanted: Mutex<Option<Want>>,
    running: Mutex<Option<Running>>,
    /// Held while a camera opens or closes.
    turn: Mutex<()>,
}

/// Shows the chosen camera, or no longer.
pub(crate) fn set(inner: &Arc<Inner>, on: bool) {
    let want = on.then(|| Want::of(&inner.settings()));
    let preview = &inner.media.preview;
    {
        let mut wanted = preview.wanted.lock();
        *wanted = want;
        inner.set_camera_preview(if on {
            CameraPreview::Starting
        } else {
            CameraPreview::Off
        });
    }
    let call = Arc::downgrade(inner);
    inner.runtime().spawn_blocking(move || {
        if let Some(inner) = call.upgrade() {
            follow(&inner);
            crate::release_elsewhere(inner);
        }
    });
}

/// Another camera, quality or background was chosen.
pub(crate) fn settings_changed(inner: &Arc<Inner>) {
    if inner.media.preview.wanted.lock().is_some() {
        set(inner, true);
    }
}

/// The running capture for the call, which releases it from now on; `None`
/// when there is none of the camera, quality and background chosen now.
pub(crate) fn take(inner: &Inner) -> Option<core::Source> {
    let preview = &inner.media.preview;
    let mut wanted = preview.wanted.lock();
    let mut running = preview.running.lock();
    let chosen = Want::of(&inner.settings());
    let Running { source, frames, .. } = running.take_if(|r| r.want == chosen)?;
    *wanted = None;
    inner.set_camera_preview(CameraPreview::Off);
    inner.close_sink(KEY, &frames);
    Some(source)
}

pub(crate) fn apply_request(inner: &Inner, request: VideoRequest) {
    if let Some(running) = &*inner.media.preview.running.lock() {
        let _ = running.source.set_video_sink_limits(limits(request));
    }
}

/// Opens and closes the camera until it is as [`Preview::wanted`] now.
/// Blocking.
fn follow(inner: &Arc<Inner>) {
    let preview = &inner.media.preview;
    let _turn = preview.turn.lock();
    let (wanted, old) = {
        let wanted = preview.wanted.lock();
        let mut running = preview.running.lock();
        if running.as_ref().map(|r| &r.want) == wanted.as_ref() {
            if running.is_some() {
                inner.set_camera_preview(CameraPreview::Live);
            }
            return;
        }
        (wanted.clone(), running.take())
    };
    if let Some(old) = old {
        inner.close_sink(KEY, &old.frames);
        let _ = old.source.set_video_sink(None);
    }
    let Some(want) = wanted else { return };
    let opened = inner.media.engine().and_then(|engine| {
        let size = logic::capture_size(false, &want.profile);
        let fake = crate::fake_media();
        capture_camera(&engine, &want.device, &want.background, size, fake)
    });
    // Chosen anew meanwhile: the change waits for its turn behind this one.
    let wanted = preview.wanted.lock();
    if wanted.as_ref() != Some(&want) {
        return;
    }
    match opened {
        Ok(source) => {
            let frames = inner.open_sink(KEY);
            let sink = frame_sink(&Arc::downgrade(inner), KEY, frames.clone(), None);
            let _ = source.set_video_sink_limits(limits(sink_request(inner, KEY)));
            let _ = source.set_video_sink(Some(sink));
            if want.background != "off" {
                let (call, frames) = (Arc::downgrade(inner), frames.clone());
                inner.runtime().spawn(watch(call, frames));
            }
            *preview.running.lock() = Some(Running {
                want,
                source,
                frames,
            });
            inner.set_camera_preview(CameraPreview::Live);
        }
        Err(e) => {
            tracing::warn!("camera preview: {e}");
            let why = texts::camera_unavailable().to_owned();
            inner.set_camera_preview(CameraPreview::Failed(why));
        }
    }
}

/// Ends the preview whose sink has the flag `frames` when its background
/// effect ended; the picture stopped by itself then.
async fn watch(call: Weak<Inner>, frames: Arc<AtomicBool>) {
    loop {
        tokio::time::sleep(BACKGROUND_POLL).await;
        let Some(inner) = call.upgrade() else { return };
        let problem = {
            let mut running = inner.media.preview.running.lock();
            let Some(this) = running.as_ref().filter(|r| Arc::ptr_eq(&r.frames, &frames)) else {
                drop(running);
                return crate::release_elsewhere(inner);
            };
            let problem = background_fares(&inner, &this.source, &this.want.background);
            problem.map(|problem| (problem, running.take()))
        };
        if let Some((problem, ended)) = problem {
            inner.close_sink(KEY, &frames);
            inner.set_camera_preview(CameraPreview::Failed(problem.text().to_owned()));
            // Stopping a capture waits for its threads.
            std::thread::spawn(move || {
                drop(ended);
                drop(inner);
            });
            return;
        }
        crate::release_elsewhere(inner);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gelabber_client::Client;

    use super::*;
    use crate::Call;

    fn until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The test pattern in place of a camera, outside a call: its picture
    /// comes, another quality opens it again, the call takes it as it runs,
    /// and once nobody wants it nothing captures.
    #[test]
    fn the_preview_shows_the_chosen_camera_and_hands_it_over() {
        let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
        let inner = &call.inner;
        inner
            .media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine without devices");
        let chosen = |profile: &str| {
            call.set_settings(CallSettings {
                camera: "test-pattern".into(),
                camera_profile: profile.into(),
                ..CallSettings::default()
            });
        };
        let width = || call.frame(KEY).map(|f| f.width);
        call.request_video(KEY, 0, 0, 0);
        chosen("balanced");
        assert!(take(inner).is_none(), "nothing runs yet");
        set(inner, true);
        until("the camera", || width() == Some(1280));
        assert_eq!(call.camera_preview(), CameraPreview::Live);
        chosen("480p30");
        until("the new quality", || width().is_some_and(|w| w < 1280));

        let source = take(inner).expect("the running capture");
        assert_eq!(source.state().expect("its state")["state"], "live");
        assert_eq!(call.camera_preview(), CameraPreview::Off);
        assert_eq!(width(), None);
        drop(source);

        set(inner, true);
        until("the camera again", || width().is_some());
        set(inner, false);
        until("the camera let go", || {
            inner.media.preview.running.lock().is_none()
        });
        assert_eq!(width(), None);
        assert!(take(inner).is_none());
    }
}
