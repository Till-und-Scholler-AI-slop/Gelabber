//! Shared by the integration tests: a mediasoup 0.36 router configured like
//! the media gateway (backend/media/src/sfu/) and the event loop that answers native
//! transport events the way the gateway does.
#![allow(dead_code)]

use gelabber_media_core::{Device, Direction, Engine, Transport, TransportEvent};
use mediasoup::prelude::*;
// Trait methods (id, produce, consume); the name is taken by the native transport.
use mediasoup::prelude::Transport as _;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    net::{IpAddr, Ipv4Addr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tokio::runtime::Handle;

/// Copy of `router_codecs` in backend/media/src/sfu/codecs.rs (v0.4.0).
pub fn router_codecs() -> Vec<RtpCodecCapability> {
    let feedback = json!([{"type":"nack"},{"type":"nack","parameter":"pli"},{"type":"ccm","parameter":"fir"},{"type":"goog-remb"},{"type":"transport-cc"}]);
    let mut codecs = vec![
        json!({"kind":"audio","mimeType":"audio/opus","clockRate":48000,"channels":2,"rtcpFeedback":[{"type":"nack"},{"type":"transport-cc"}]}),
        json!({"kind":"video","mimeType":"video/VP8","clockRate":90000,"rtcpFeedback":feedback}),
    ];
    for profile in [0, 1] {
        codecs.push(json!({"kind":"video","mimeType":"video/VP9","clockRate":90000,"parameters":{"profile-id":profile},"rtcpFeedback":feedback}));
    }
    for (profile, mode) in [
        ("42e01f", 1),
        ("42001f", 1),
        ("42e01f", 0),
        ("42001f", 0),
        ("640032", 1),
    ] {
        codecs.push(json!({"kind":"video","mimeType":"video/H264","clockRate":90000,"parameters":{"profile-level-id":profile,"packetization-mode":mode,"level-asymmetry-allowed":1},"rtcpFeedback":feedback}));
    }
    codecs.push(json!({"kind":"video","mimeType":"video/AV1","clockRate":90000,"parameters":{"profile":0},"rtcpFeedback":feedback}));
    serde_json::from_value(Value::Array(codecs)).unwrap()
}

/// Same checks as `validate_parameters` in backend/media/src/sfu/codecs.rs.
pub fn validate_like_server(kind: &str, rtp: &RtpParameters) {
    assert!(
        !rtp.codecs.is_empty() && rtp.codecs.len() <= 16,
        "codec count"
    );
    assert!(rtp.encodings.len() <= 3, "at most three encodings");
    assert!(rtp.header_extensions.len() <= 32, "header extension count");
    let first = serde_json::to_value(&rtp.codecs[0]).unwrap();
    let mime = first["mimeType"].as_str().unwrap().to_ascii_lowercase();
    if kind == "video" {
        assert!(
            matches!(
                mime.as_str(),
                "video/vp8" | "video/vp9" | "video/h264" | "video/av1"
            ),
            "video codec {mime}"
        );
        // VP9 and AV1 come as one stream or SVC, never as simulcast layers.
        if matches!(mime.as_str(), "video/vp9" | "video/av1") {
            assert!(rtp.encodings.len() <= 1, "{mime} takes one encoding");
        }
    } else {
        assert_eq!(mime, "audio/opus");
        assert!(rtp.encodings.len() <= 1);
    }
}

/// Where the test's mediasoup listens, given the value of
/// GELABBER_TEST_LISTEN_IP: 127.0.0.1 unless it names another address of this
/// machine. libwebrtc gathers no loopback candidate and sends from the
/// machine's own address. Linux carries that to 127.0.0.1; a system that
/// keeps the two apart (reported of Windows, whose CI job tries it and sets
/// the variable) needs the server on the machine's address.
pub fn listen_ip_from(configured: Option<&str>) -> IpAddr {
    match configured {
        Some(ip) if !ip.is_empty() => ip
            .parse()
            .unwrap_or_else(|_| panic!("GELABBER_TEST_LISTEN_IP is no IP address: {ip}")),
        _ => IpAddr::V4(Ipv4Addr::LOCALHOST),
    }
}

/// The address for this run, from its environment.
pub fn listen_ip() -> IpAddr {
    listen_ip_from(std::env::var("GELABBER_TEST_LISTEN_IP").ok().as_deref())
}

thread_local! {
    /// On a worker's thread: dropped when the thread ends, which is how
    /// [`Server::close`] knows.
    static WORKER_THREAD: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
}

/// The server's producers of one native transport, in the order they came.
pub type Producers = Arc<Mutex<Vec<Producer>>>;

/// The server's half of the native producer `id`.
pub fn at_server(producers: &Producers, id: &str) -> Producer {
    let producers = producers.lock().unwrap();
    let found = producers.iter().find(|p| p.id().to_string() == id);
    found.cloned().unwrap()
}

/// A thread that answers a native transport's events.
struct Serving {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// The server's side of a test: a mediasoup worker with the gateway's router.
/// A test ends with [`Server::close`], after the function that held the call
/// has returned and dropped everything in it.
pub struct Server {
    pub router: Router,
    webrtc: WebRtcServer,
    worker: Worker,
    /// Carries the worker's requests, its closing among them.
    manager: WorkerManager,
    runtime: Handle,
    serving: Mutex<Vec<Serving>>,
    /// Disconnected once the worker's thread has ended.
    worker_thread: Mutex<mpsc::Receiver<()>>,
}

impl Server {
    pub async fn start() -> Self {
        if std::env::var_os("GELABBER_MEDIA_LOG").is_some() {
            gelabber_media_core::set_log_level(gelabber_media_core::LogLevel::Info);
        }
        let manager = WorkerManager::new();
        let (alive, worker_thread) = mpsc::channel();
        let mut settings = WorkerSettings::default();
        // Runs on the worker's thread, and is dropped before the worker runs.
        settings.thread_initializer = Some(Arc::new(move || {
            WORKER_THREAD.with(|slot| *slot.borrow_mut() = Some(alive.clone()));
        }));
        let worker = manager.create_worker(settings).await.unwrap();
        let router = worker
            .create_router(RouterOptions::new(router_codecs()))
            .await
            .unwrap();
        let listen = ListenInfo {
            protocol: Protocol::Udp,
            ip: listen_ip(),
            announced_address: None,
            expose_internal_ip: false,
            port: None,
            port_range: Some(20000..=30000),
            flags: None,
            send_buffer_size: None,
            recv_buffer_size: None,
        };
        let webrtc = worker
            .create_webrtc_server(WebRtcServerOptions::new(WebRtcServerListenInfos::new(
                listen,
            )))
            .await
            .unwrap();
        Self {
            router,
            webrtc,
            worker,
            manager,
            runtime: Handle::current(),
            serving: Mutex::new(Vec::new()),
            worker_thread: Mutex::new(worker_thread),
        }
    }

    /// A native device of `engine`, loaded with the router's capabilities.
    pub fn device(&self, engine: &Engine) -> Device {
        let device = Device::new(engine).unwrap();
        let capabilities = serde_json::to_value(self.router.rtp_capabilities()).unwrap();
        device.load(&capabilities).unwrap();
        device
    }

    /// A transport of `device` whose events are answered: the native half, the
    /// server's half and what the native half produces at the server.
    pub async fn connect(
        &self,
        device: &Device,
        direction: Direction,
    ) -> (Transport, WebRtcTransport, Producers) {
        let (at_server, params) = self.transport().await;
        let (native, events) = Transport::new(device, direction, &params).unwrap();
        let producers = Producers::default();
        self.serve(native.clone(), at_server.clone(), events, producers.clone());
        (native, at_server, producers)
    }

    /// Mirrors `ClientFrame::CreateTransport` in backend/media/src/sfu/rpc.rs.
    pub async fn transport(&self) -> (WebRtcTransport, Value) {
        let mut options = WebRtcTransportOptions::new_with_server(self.webrtc.clone());
        options.enable_tcp = false;
        options.prefer_udp = true;
        options.initial_available_outgoing_bitrate = 8_000_000;
        let transport = self.router.create_webrtc_transport(options).await.unwrap();
        let params = json!({
            "id": transport.id(),
            "iceParameters": transport.ice_parameters(),
            "iceCandidates": transport.ice_candidates(),
            "dtlsParameters": transport.dtls_parameters(),
        });
        (transport, params)
    }

    /// Answers the events of `native` the way the media gateway does, on a
    /// thread of its own until [`Server::close`]. The thread holds the native
    /// transport, which holds the sender of `events`: the transport closes
    /// only once the thread has ended, however many handles the test drops.
    pub fn serve(
        &self,
        native: Transport,
        server: WebRtcTransport,
        events: mpsc::Receiver<TransportEvent>,
        producers: Producers,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, runtime) = (stop.clone(), self.runtime.clone());
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                match events.recv_timeout(Duration::from_millis(50)) {
                    Ok(event) => answer(&runtime, &native, &server, &producers, event),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        self.serving.lock().unwrap().push(Serving { stop, thread });
    }

    /// Ends the call and returns once nothing of it runs any more: the
    /// threads that answered the native transports, with them the native
    /// transports, devices and engines the test has dropped, and then the
    /// worker and its thread.
    ///
    /// A test that returns without it leaves all of that running while the
    /// process exits. libwebrtc keeps sending STUN requests, the worker
    /// checks them with OpenSSL, and exit handlers take OpenSSL apart under
    /// it: a segmentation fault after every test passed.
    ///
    /// Every transport, producer and consumer of the server keeps the worker
    /// running. They are to be dropped before this, most simply by returning
    /// from the function that held them.
    pub async fn close(self) {
        let Self {
            router,
            webrtc,
            worker,
            manager,
            serving,
            worker_thread,
            ..
        } = self;
        blocking(move || {
            for serving in serving.into_inner().unwrap() {
                serving.stop.store(true, Ordering::Release);
                serving
                    .thread
                    .join()
                    .expect("the thread that answers a native transport");
            }
        })
        .await;
        drop((router, webrtc, worker));
        let ended = blocking(move || {
            let worker_thread = worker_thread.into_inner().unwrap();
            worker_thread.recv_timeout(Duration::from_secs(20))
        })
        .await;
        assert_eq!(
            ended,
            Err(RecvTimeoutError::Disconnected),
            "the mediasoup worker still runs: a transport, producer or consumer of the server \
             outlived the test"
        );
        // Only now: the worker's closing went through its executor.
        drop(manager);
    }
}

/// One native transport event, answered the way the media gateway does.
fn answer(
    runtime: &Handle,
    native: &Transport,
    server: &WebRtcTransport,
    producers: &Mutex<Vec<Producer>>,
    event: TransportEvent,
) {
    match event {
        TransportEvent::Connect {
            request,
            dtls_parameters,
        } => {
            let dtls_parameters: DtlsParameters = serde_json::from_value(dtls_parameters).unwrap();
            let result = runtime
                .block_on(server.connect(WebRtcTransportRemoteParameters { dtls_parameters }));
            native
                .respond(
                    request,
                    result.map(|()| json!({})).map_err(|e| e.to_string()),
                )
                .unwrap();
        }
        TransportEvent::Produce {
            request,
            kind,
            rtp_parameters,
            ..
        } => {
            let mut rtp: RtpParameters = serde_json::from_value(rtp_parameters).unwrap();
            // As backend/media/src/sfu/rpc.rs: a RID-only offer (simulcast without an
            // audio or single-layer section before it) carries no CNAME, and
            // the worker refuses Some("") but picks one for None.
            if rtp.rtcp.cname.as_deref() == Some("") {
                rtp.rtcp.cname = None;
            }
            validate_like_server(&kind, &rtp);
            let media = if kind == "audio" {
                MediaKind::Audio
            } else {
                MediaKind::Video
            };
            let result = runtime.block_on(server.produce(ProducerOptions::new(media, rtp)));
            let answer = result
                .map(|producer| {
                    let id = producer.id().to_string();
                    producers.lock().unwrap().push(producer);
                    json!({ "id": id })
                })
                .map_err(|e| e.to_string());
            native.respond(request, answer).unwrap();
        }
        TransportEvent::ConnectionState(state) => {
            eprintln!("native {:?} transport: {state}", native.direction());
        }
    }
}

/// Plays `producer` here, once the server's half is resumed; that half ends
/// the sound or the picture when it is dropped.
pub async fn consume(
    device: &Device,
    server_recv: &WebRtcTransport,
    recv: &Transport,
    producer: &Producer,
) -> (Consumer, gelabber_media_core::Consumer) {
    let caps: RtpCapabilities = serde_json::from_value(device.rtp_capabilities().unwrap()).unwrap();
    let mut options = ConsumerOptions::new(producer.id(), caps);
    options.paused = true;
    let server_consumer = server_recv.consume(options).await.unwrap();
    let announcement = json!({
        "id": server_consumer.id(),
        "producerId": producer.id(),
        "kind": producer.kind(),
        "rtpParameters": server_consumer.rtp_parameters(),
    });
    let recv = recv.clone();
    let consumer = blocking(move || recv.consume(&announcement)).await.unwrap();
    server_consumer.resume().await.unwrap();
    (server_consumer, consumer)
}

pub async fn wait_for<F, Fut>(what: &str, timeout: Duration, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let start = Instant::now();
    while start.elapsed() < timeout {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("timed out waiting for {what}");
}

pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

/// The sender's own view of each layer it encodes.
pub fn outbound_rtp(producer: &gelabber_media_core::Producer) -> Value {
    let layers = producer.stats().unwrap();
    let layers = layers.as_array().into_iter().flatten();
    layers
        .filter(|s| s["type"] == "outbound-rtp")
        .map(|s| {
            json!({
                "rid": s["rid"], "active": s["active"],
                "frameWidth": s["frameWidth"], "frameHeight": s["frameHeight"],
                "framesEncoded": s["framesEncoded"], "bytesSent": s["bytesSent"],
                "targetBitrate": s["targetBitrate"],
                "qualityLimitationReason": s["qualityLimitationReason"],
                "encoderImplementation": s["encoderImplementation"],
            })
        })
        .collect()
}

/// Waits until RTP of two simulcast layers reached the server's producer and
/// returns the sizes the native producer encodes them at, the small layer
/// first. Fails with the sender's view of its layers when they do not come.
pub async fn simulcast_sizes(
    name: &str,
    native: &gelabber_media_core::Producer,
    at_server: &Producer,
) -> Vec<(u64, u64)> {
    let start = Instant::now();
    let (mut live, mut sizes) = (0, Vec::new());
    while (live, sizes.len()) != (2, 2) && start.elapsed() < Duration::from_secs(30) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let stats = at_server.get_stats().await.unwrap_or_default();
        live = stats.iter().filter(|s| s.byte_count > 0).count();
        sizes = encoded_sizes(native);
    }
    eprintln!(
        "{name}: {live} live layer(s) after {:?}: {}",
        start.elapsed(),
        outbound_rtp(native)
    );
    assert_eq!(live, 2, "{name} sends both simulcast layers");
    sizes
}

/// The sizes the native producer encodes its layers at, the smallest first.
pub fn encoded_sizes(native: &gelabber_media_core::Producer) -> Vec<(u64, u64)> {
    let mut sizes: Vec<_> = outbound_rtp(native)
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|layer| {
            Some((
                layer["frameWidth"].as_u64()?,
                layer["frameHeight"].as_u64()?,
            ))
        })
        .collect();
    sizes.sort_unstable();
    sizes
}

/// The two layers of a `width` x `height` picture with the small one at
/// 1/`factor`, the small one first: the picture keeps of each side what
/// divides by the factor, and the small layer is that divided, to the pixel.
/// (A local source keeps multiples of 4 by itself; the factors here are 4
/// and 8.)
pub fn layers_of(width: u64, height: u64, factor: u64) -> Vec<(u64, u64)> {
    let whole = (width - width % factor, height - height % factor);
    vec![(whole.0 / factor, whole.1 / factor), whole]
}

/// Whether the native device's RTP capabilities list `mime` (e.g.
/// "video/h264").
pub fn can_receive(capabilities: &Value, mime: &str) -> bool {
    capabilities["codecs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|codec| codec["mimeType"].as_str())
        .any(|found| found.eq_ignore_ascii_case(mime))
}

/// What in the environment says the core must have H264, given the values of
/// GELABBER_EXPECT_H264 and GELABBER_EXPECT_ENCODER (or _DECODER): the first
/// set to 1, or the second naming the H264 encoder (or decoder) a test is to
/// find.
pub fn h264_demanded_by(
    expect_h264: Option<&str>,
    expect_encoder: Option<&str>,
) -> Option<&'static str> {
    if expect_h264 == Some("1") {
        Some("GELABBER_EXPECT_H264=1")
    } else if expect_encoder.is_some_and(|name| !name.is_empty()) {
        Some("GELABBER_EXPECT_ENCODER or _DECODER is set")
    } else {
        None
    }
}

/// [`h264_demanded_by`] for this run, from its environment.
pub fn h264_demanded() -> Option<&'static str> {
    let var = |name| std::env::var(name).ok();
    let encoder = var("GELABBER_EXPECT_ENCODER").or_else(|| var("GELABBER_EXPECT_DECODER"));
    h264_demanded_by(var("GELABBER_EXPECT_H264").as_deref(), encoder.as_deref())
}

/// Whether the H264 half of a test runs. The Windows core has H264 only where
/// Media Foundation has its codecs, so a device without it only skips that
/// half; GELABBER_EXPECT_H264=1 (set where
/// the core is built with H264, as on Linux) turns a missing codec into a
/// failure instead, and so do GELABBER_EXPECT_ENCODER and _DECODER: their
/// checks need an H264 producer and consumer.
pub fn h264_under_test(capabilities: &Value) -> bool {
    let available = can_receive(capabilities, "video/h264");
    if let Some(demand) = h264_demanded() {
        assert!(available, "{demand}, but the native device has no H264");
    }
    available
}

/// With `variable` (GELABBER_EXPECT_ENCODER for H264,
/// GELABBER_EXPECT_AV1_ENCODER) set, some outbound-rtp entry's
/// `encoderImplementation` must contain it (e.g. "GStreamer x264enc").
pub fn check_encoder(name: &str, stats: &Value, variable: &str) {
    let Ok(expected) = std::env::var(variable) else {
        return;
    };
    let found: Vec<String> = stats
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["type"] == "outbound-rtp")
        .filter_map(|s| s["encoderImplementation"].as_str().map(str::to_owned))
        .collect();
    eprintln!("{name} encoder: {found:?}");
    assert!(
        found.iter().any(|i| i.contains(&expected)),
        "{name} encoder {found:?}, expected {expected}"
    );
}

/// With `variable` (GELABBER_EXPECT_DECODER for H264,
/// GELABBER_EXPECT_AV1_DECODER) set, some inbound-rtp entry of a consumer's
/// stats must name it as `decoderImplementation` (e.g. "GStreamer
/// avdec_h264"). For a GStreamer element (`element`, true where one is
/// expected), `video_codecs` must report it under `codec` ("h264", "av1").
pub fn check_decoder(name: &str, stats: &Value, variable: &str, codec: &str, element: bool) {
    let Ok(expected) = std::env::var(variable) else {
        return;
    };
    let found: Vec<String> = stats["rtc"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["type"] == "inbound-rtp")
        .filter_map(|s| s["decoderImplementation"].as_str().map(str::to_owned))
        .collect();
    eprintln!("{name} decoder: {found:?}");
    assert!(
        found.iter().any(|i| i.contains(&expected)),
        "{name} decoder {found:?}, expected {expected}"
    );
    if !element {
        return;
    }
    let codecs = gelabber_media_core::video_codecs().unwrap();
    let reported = codecs[codec]["decoder"].as_str().unwrap_or_default();
    assert!(
        !reported.is_empty() && expected.contains(reported),
        "video_codecs {codecs}, expected {expected}"
    );
}

/// Builds `desktop/native/tests/<name>.cc`, plain C++ without the core's
/// libraries, with the host's compiler (GELABBER_HOST_CXX, else c++) and
/// runs it. Without a compiler it skips, which fails in CI.
pub fn run_host_test(name: &str, what: &str) {
    let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../native");
    let compiler = std::env::var("GELABBER_HOST_CXX").unwrap_or_else(|_| "c++".to_owned());
    let program = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let built = std::process::Command::new(&compiler)
        .args(["-std=c++20", "-O2", "-I"])
        .arg(native.join("src"))
        .arg("-o")
        .arg(&program)
        .arg(native.join(format!("tests/{name}.cc")))
        .output();
    let built = match built {
        Ok(built) => built,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            gelabber_testing::missing(&format!("the C++ compiler {compiler:?}"));
            return;
        }
        Err(error) => panic!("{compiler}: {error}"),
    };
    assert!(
        built.status.success(),
        "{compiler} on {name}.cc: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let run = std::process::Command::new(&program)
        .output()
        .expect("the built test");
    let said = String::from_utf8_lossy(&run.stdout);
    eprint!("{said}");
    assert!(run.status.success(), "{what}:\n{said}");
}
