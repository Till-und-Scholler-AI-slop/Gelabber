//! "Video nur in Software kodieren" (GEL-190) against mediasoup: the switch
//! takes the next encoder off the system's hardware, and a video that already
//! runs keeps sending. A file of its own, as the switch holds for the whole
//! process.
//!
//! Machines without AV1 hardware have GStreamer's av1enc stand in for it on
//! Linux, as it sits in front of libaom like a GPU's encoder.

mod common;

use common::{Server, blocking, can_receive, wait_for};
use gelabber_media_core::{
    Audio, Device, Direction, Engine, Producer, Source, Transport, set_software_video_encoding,
    video_codecs,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_switch_takes_the_next_encoder_off_the_hardware() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("GELABBER_AV1_ENCODER").is_none() {
        // SAFETY: this process's only test, before any engine reads it.
        unsafe { std::env::set_var("GELABBER_AV1_ENCODER", "av1enc") };
    }
    let server = Server::start().await;
    switch(&server).await;
    server.close().await;
}

async fn encoder(producer: &Producer) -> (String, bool) {
    let found = || {
        let stats = producer.stats().unwrap();
        let sent = stats
            .as_array()?
            .iter()
            .find(|s| s["type"] == "outbound-rtp" && s["framesEncoded"].as_u64() > Some(0))?;
        let name = sent["encoderImplementation"].as_str()?.to_owned();
        Some((name, sent["powerEfficientEncoder"] == true))
    };
    wait_for("an encoded picture", Duration::from_secs(20), || async {
        found().is_some()
    })
    .await;
    found().expect("an encoder")
}

fn frames_encoded(producer: &Producer) -> u64 {
    let stats = producer.stats().unwrap();
    let sent = stats.as_array().unwrap().iter();
    sent.filter_map(|s| s["framesEncoded"].as_u64()).sum()
}

async fn sends_on(producer: &Producer) {
    let before = frames_encoded(producer);
    wait_for("another picture", Duration::from_secs(20), || async {
        frames_encoded(producer) > before
    })
    .await;
}

async fn switch(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();
    let device = Device::new(&engine).unwrap();
    let caps = serde_json::to_value(server.router.rtp_capabilities()).unwrap();
    device.load(&caps).unwrap();
    let (server_send, params) = server.transport().await;
    let (send, events) = Transport::new(&device, Direction::Send, &params).unwrap();
    server.serve(
        send.clone(),
        server_send,
        events,
        Arc::new(Mutex::new(Vec::new())),
    );
    let produce = |codec: &'static str| {
        let source = Source::test_pattern(&engine, 640, 360, 30).unwrap();
        let send = send.clone();
        let options = json!({ "codec": codec, "encodings": [{ "maxBitrate": 300_000 }] });
        blocking(move || send.produce(&source, &options).unwrap())
    };
    let mic = Source::microphone(&engine, &json!({})).unwrap();
    let audio = {
        let send = send.clone();
        blocking(move || send.produce(&mic, &json!({})).unwrap()).await
    };
    let codecs = video_codecs().unwrap();
    eprintln!("system video codecs: {codecs}");
    let system_av1 = codecs["av1"]["encoder"].as_str();

    let before = produce("video/AV1").await;
    let first = encoder(&before).await;
    assert_eq!(
        first.0.contains("libaom"),
        system_av1.is_none(),
        "{first:?}, the system has {system_av1:?}"
    );

    set_software_video_encoding(true);
    sends_on(&before).await;
    assert_eq!(encoder(&before).await, first, "the switch alone");
    let soft = produce("video/AV1").await;
    let (name, hardware) = encoder(&soft).await;
    assert!(name.contains("libaom") && !hardware, "{name}");
    // The new video made libwebrtc create this one's encoder anew, then in
    // software as well.
    sends_on(&before).await;
    drop((before, soft));

    let software = &codecs["h264"]["softwareEncoder"];
    if can_receive(&device.rtp_capabilities().unwrap(), "video/h264") && *software != Value::Null {
        let h264 = produce("video/H264").await;
        let (name, hardware) = encoder(&h264).await;
        assert!(name.contains(software.as_str().unwrap()), "{name}");
        assert!(!hardware, "{name}");
    }

    set_software_video_encoding(false);
    let after = produce("video/AV1").await;
    assert_eq!(encoder(&after).await, first, "and it goes back");
    drop(audio);
}
