//! A call against the seeded stack (web/scripts/parity), with fake media:
//! Lena joins Sofa where Jonas (camera) and Mira (muted) wait in headless
//! Chromium (call.mjs, which this test starts and stops).
//!
//!   GELABBER_TEST_SERVER=http://127.0.0.1:5180 \
//!   cargo test -p gelabber-call --features media --test live -- --ignored --nocapture
#![cfg(feature = "media")]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gelabber_call::{Call, CallStatus, LiveSource, MicTestUse, VideoKey};
use gelabber_client::{Client, GatewayEvent, GatewayStatus, ServerFrame, SigKind, TrackKind};
use parking_lot::Mutex;
use serde_json::Value;
use uuid::Uuid;

/// The `sig` frames about Lena that her observer saw.
type Seen = Arc<Mutex<Vec<(SigKind, Option<TrackKind>)>>>;

/// This tree's web/scripts/parity, where the seed writes its fixture.
fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/scripts/parity")
}

/// The folder of the call.mjs that drives the web client the stack serves:
/// GELABBER_PARITY_CALL_DIR for the previous minor's release, whose own
/// call.mjs knows its client (desktop/live-stack.sh), else this tree's.
fn call_dir() -> PathBuf {
    std::env::var_os("GELABBER_PARITY_CALL_DIR").map_or_else(parity_dir, PathBuf::from)
}

/// call.mjs, ended with SIGTERM so the browsers leave cleanly.
struct People(std::process::Child);

impl People {
    fn start(spec: &[&str]) -> Self {
        let mut child = std::process::Command::new("node")
            .current_dir(call_dir().join("../.."))
            .arg(call_dir().join("call.mjs"))
            .env("GELABBER_PARITY_FIXTURE", parity_dir().join("fixture.json"))
            .args(spec)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("node call.mjs");
        let out = child.stdout.take().expect("stdout");
        let mut lines = BufReader::new(out).lines();
        loop {
            // call.mjs ending first means someone did not get into the call.
            let line = lines
                .next()
                .expect("call.mjs ended before everyone was in the call")
                .expect("call.mjs output");
            eprintln!("call.mjs: {line}");
            if line.contains("in the call") {
                break;
            }
        }
        Self(child)
    }
}

impl Drop for People {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill")
            .arg(self.0.id().to_string())
            .status();
        let _ = self.0.wait();
    }
}

fn wait(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("ok after {:?}: {what}", start.elapsed());
}

fn signed_in(base: &str, email: &str, password: &str, server: Uuid) -> Client {
    let client = Client::new(base).expect("client");
    client.login_blocking(email, password).expect("login");
    client.bootstrap();
    wait("gateway open", Duration::from_secs(20), || {
        client.with_state(|s| s.gateway == GatewayStatus::Open && s.servers_loaded)
    });
    client.open_server(server);
    wait("server detail", Duration::from_secs(20), || {
        client.with_state(|s| s.server_details.contains_key(&server))
    });
    client
}

#[test]
#[ignore = "needs the seeded stack (GELABBER_TEST_SERVER) and call.mjs; runs in e2e-extended.yml after merges (GEL-376)"]
fn lena_joins_sofa_with_jonas_and_mira() {
    let base =
        std::env::var("GELABBER_TEST_SERVER").expect("GELABBER_TEST_SERVER, the seeded stack");
    // SAFETY: set before any thread of this test reads the environment.
    unsafe { std::env::set_var("GELABBER_FAKE_MEDIA", "1") };
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(parity_dir().join("fixture.json")).unwrap())
            .unwrap();
    let id = |v: &Value| v.as_str().unwrap().parse::<Uuid>().unwrap();
    let password = fixture["password"].as_str().unwrap();
    let home = id(&fixture["servers"]["home"]["id"]);
    let sofa = id(&fixture["servers"]["home"]["channels"]["Sofa"]);
    let lena = id(&fixture["users"]["lena"]["id"]);
    let jonas = id(&fixture["users"]["jonas"]["id"]);
    let mira = id(&fixture["users"]["mira"]["id"]);
    let tom = id(&fixture["users"]["tom"]["id"]);

    let _people = People::start(&["Sofa", "jonas:camera,mira:muted"]);

    // Jonas' second session, outside the call: what the others see of Lena.
    let observer = signed_in(
        &base,
        fixture["users"]["jonas"]["email"].as_str().unwrap(),
        password,
        home,
    );
    let published: Seen = Arc::default();
    {
        let published = published.clone();
        observer.set_voice_hook(Some(Arc::new(move |event: &GatewayEvent| {
            if let GatewayEvent::Frame(ServerFrame::Sig(sig)) = event
                && sig.u == Some(lena)
            {
                published.lock().push((sig.t, sig.k));
            }
        })));
    }
    let seat_of_lena =
        || observer.with_state(|s| s.voice.get(&home).and_then(|v| v.get(&lena)).copied());

    let client = signed_in(
        &base,
        fixture["users"]["lena"]["email"].as_str().unwrap(),
        password,
        home,
    );
    let call = Call::new(client.clone());
    call.join(home, sofa);
    wait("connected", Duration::from_secs(30), || {
        call.with_state(|s| s.status == CallStatus::Connected)
    });
    wait(
        "Jonas and Mira in the room",
        Duration::from_secs(10),
        || {
            call.with_state(|s| {
                let ids: Vec<Uuid> = s.participants.iter().map(|p| p.user).collect();
                ids.contains(&lena) && ids.contains(&jonas) && ids.contains(&mira)
            })
        },
    );
    assert!(
        call.with_state(|s| s.participants.iter().any(|p| p.user == mira && p.muted)),
        "Mira is muted"
    );
    wait("the others see Lena", Duration::from_secs(10), || {
        seat_of_lena().is_some_and(|o| o.channel_id == sofa)
    });
    wait(
        "Lena announces her microphone",
        Duration::from_secs(10),
        || published.lock().contains(&(SigKind::P, Some(TrackKind::A))),
    );

    // Jonas' fake microphone beeps: his voice is consumed and plays.
    wait("Jonas' tone is heard", Duration::from_secs(15), || {
        call.levels().get(&jonas).is_some_and(|l| *l > 0.0)
    });

    call.set_muted(true);
    wait("muted for the others", Duration::from_secs(10), || {
        seat_of_lena().is_some_and(|o| o.muted)
    });
    call.set_muted(false);
    wait("unmuted for the others", Duration::from_secs(10), || {
        seat_of_lena().is_some_and(|o| !o.muted)
    });
    call.set_deafened(true);
    wait("deafened for the others", Duration::from_secs(10), || {
        seat_of_lena().is_some_and(|o| o.deafened)
    });
    call.set_deafened(false);
    wait(
        "hearing again for the others",
        Duration::from_secs(10),
        || seat_of_lena().is_some_and(|o| !o.deafened && !o.muted),
    );

    // Jonas' camera arrives as frames.
    wait("Jonas' camera", Duration::from_secs(20), || {
        call.frame(VideoKey::camera(jonas))
            .is_some_and(|f| f.serial > 5 && f.width > 0)
    });
    let frame = call.frame(VideoKey::camera(jonas)).unwrap();
    eprintln!("Jonas' camera: {}x{}", frame.width, frame.height);

    // Lena's microphone test mutes her for the others, and gives the
    // microphone back (GEL-170). Fake media has no capture to test, which
    // ends it as any failure does.
    let muted_before = published.lock().len();
    call.start_mic_test(MicTestUse::Dialog);
    wait(
        "muted by the test, then not",
        Duration::from_secs(10),
        || {
            published.lock()[muted_before..]
                .iter()
                .filter(|(t, _)| *t == SigKind::M)
                .count()
                == 2
        },
    );
    assert!(!call.with_state(|s| s.muted || s.test_muted));
    call.stop_mic_test();

    // Lena's camera: the test pattern, first for her alone.
    call.preview_camera(true);
    wait("the camera's preview", Duration::from_secs(10), || {
        call.frame(VideoKey::CAMERA_PREVIEW).is_some()
    });
    assert!(!published.lock().contains(&(SigKind::P, Some(TrackKind::V))));
    // Then on air, its preview, and the others see it.
    call.set_camera(true);
    wait("own camera preview", Duration::from_secs(10), || {
        call.frame(VideoKey::camera(lena))
            .is_some_and(|f| f.serial > 5)
    });
    wait("the others see the camera", Duration::from_secs(10), || {
        published.lock().contains(&(SigKind::P, Some(TrackKind::V)))
    });
    assert!(call.with_state(|s| {
        s.participants
            .iter()
            .any(|p| p.me && p.camera == Some(VideoKey::camera(lena)))
    }));
    // The media connection drops: the seat is rebuilt with what was sent.
    let before = published.lock().len();
    call.simulate_media_loss();
    wait("reconnecting", Duration::from_secs(5), || {
        call.with_state(|s| s.status != CallStatus::Connected)
    });
    wait("connected again", Duration::from_secs(30), || {
        call.with_state(|s| s.status == CallStatus::Connected)
    });
    wait(
        "camera and microphone announced again",
        Duration::from_secs(10),
        || {
            let seen = published.lock();
            let again = &seen[before..];
            again.contains(&(SigKind::P, Some(TrackKind::A)))
                && again.contains(&(SigKind::P, Some(TrackKind::V)))
        },
    );
    wait("Jonas' camera again", Duration::from_secs(20), || {
        call.frame(VideoKey::camera(jonas))
            .is_some_and(|f| f.serial > 5)
    });
    wait("Jonas heard again", Duration::from_secs(15), || {
        call.levels().get(&jonas).is_some_and(|l| *l > 0.0)
    });
    call.set_camera(false);
    wait("camera off for the others", Duration::from_secs(10), || {
        published.lock().contains(&(SigKind::U, Some(TrackKind::V)))
    });

    // Tom joins natively and watches Lena's Live (a test pattern).
    let tom_client = signed_in(
        &base,
        fixture["users"]["tom"]["email"].as_str().unwrap(),
        password,
        home,
    );
    let tom_call = Call::new(tom_client);
    tom_call.join(home, sofa);
    wait("Tom connected", Duration::from_secs(30), || {
        tom_call.with_state(|s| s.status == CallStatus::Connected && s.watch_supported)
    });
    wait("Lena sees Tom", Duration::from_secs(10), || {
        call.with_state(|s| s.participants.iter().any(|p| p.user == tom))
    });
    call.start_live(LiveSource::Screen { with_audio: true });
    wait("own Live preview", Duration::from_secs(10), || {
        call.frame(VideoKey::live(lena))
            .is_some_and(|f| f.serial > 5)
    });
    wait("the others see the Live", Duration::from_secs(10), || {
        published.lock().contains(&(SigKind::P, Some(TrackKind::S)))
    });
    wait("Tom sees Lena live", Duration::from_secs(10), || {
        tom_call.with_state(|s| {
            s.participants
                .iter()
                .any(|p| p.user == lena && p.live == Some(VideoKey::live(lena)) && !p.watching)
        })
    });
    assert!(
        tom_call.frame(VideoKey::live(lena)).is_none(),
        "a Live comes only when watched"
    );
    tom_call.request_video(VideoKey::live(lena), 640, 360, 15);
    tom_call.watch(lena, true);
    wait("Tom watches the Live", Duration::from_secs(20), || {
        tom_call
            .frame(VideoKey::live(lena))
            .is_some_and(|f| f.serial > 3)
    });
    let live = tom_call.frame(VideoKey::live(lena)).unwrap();
    eprintln!("Live at Tom: {}x{}", live.width, live.height);
    assert!(
        live.width <= 640 && live.height <= 360,
        "sized by request_video"
    );
    // GEL-209: the Live's figures, as Lena sends and as Tom receives it.
    wait("the Live's figures", Duration::from_secs(15), || {
        [&call, &tom_call].into_iter().all(|call| {
            call.watch_pictures();
            call.with_state(|s| {
                s.pictures.get(&VideoKey::live(lena)).is_some_and(|p| {
                    p.width.is_some_and(|w| w > 0)
                        && p.codec.is_some()
                        && p.bitrate_bps.is_some_and(|rate| rate > 0.0)
                })
            })
        })
    });
    tom_call.watch(lena, false);
    wait("watching ends", Duration::from_secs(5), || {
        tom_call.frame(VideoKey::live(lena)).is_none()
    });
    // Quick toggles reach the server in order: the last one wins.
    tom_call.watch(lena, true);
    tom_call.watch(lena, false);
    tom_call.watch(lena, true);
    wait("Tom watches again", Duration::from_secs(20), || {
        tom_call
            .frame(VideoKey::live(lena))
            .is_some_and(|f| f.serial > 3)
    });
    tom_call.watch(lena, false);
    wait("watching ends again", Duration::from_secs(5), || {
        tom_call.frame(VideoKey::live(lena)).is_none()
    });
    // GEL-454: Tom watches until the Live ends; its end takes the watch
    // along, and Lena's next Live asks again.
    tom_call.watch(lena, true);
    wait("Tom watches until the end", Duration::from_secs(20), || {
        tom_call
            .frame(VideoKey::live(lena))
            .is_some_and(|f| f.serial > 3)
    });
    call.stop_live();
    wait("Live off for the others", Duration::from_secs(10), || {
        published.lock().contains(&(SigKind::U, Some(TrackKind::S)))
    });
    let lena_at_tom = || {
        tom_call.with_state(|s| {
            s.participants
                .iter()
                .find(|p| p.user == lena)
                .map(|p| (p.live.is_some(), p.watching))
        })
    };
    wait(
        "the end takes Tom's watch along",
        Duration::from_secs(10),
        || lena_at_tom() == Some((false, false)) && tom_call.frame(VideoKey::live(lena)).is_none(),
    );
    call.start_live(LiveSource::Screen { with_audio: true });
    wait(
        "Lena's next Live asks Tom again",
        Duration::from_secs(10),
        || lena_at_tom() == Some((true, false)),
    );
    tom_call.watch(lena, true);
    wait("Tom watches the next Live", Duration::from_secs(20), || {
        tom_call
            .frame(VideoKey::live(lena))
            .is_some_and(|f| f.serial > 3)
    });
    let ended = || {
        published
            .lock()
            .iter()
            .filter(|seen| **seen == (SigKind::U, Some(TrackKind::S)))
            .count()
    };
    call.stop_live();
    wait(
        "the next Live off for the others",
        Duration::from_secs(10),
        || ended() >= 2,
    );
    tom_call.leave();

    call.leave();
    assert_eq!(call.state().status, CallStatus::Idle);
    wait("no stray seat", Duration::from_secs(10), || {
        seat_of_lena().is_none()
    });
    let seat_of_tom =
        || observer.with_state(|s| s.voice.get(&home).and_then(|v| v.get(&tom)).copied());
    wait("Tom left", Duration::from_secs(10), || {
        seat_of_tom().is_none()
    });
    // The seat stays gone (no rebuild after leaving).
    std::thread::sleep(Duration::from_secs(3));
    assert!(seat_of_lena().is_none(), "Lena came back");
    assert!(seat_of_tom().is_none(), "Tom came back");
}
