use std::collections::VecDeque;

use tokio::sync::Notify;
use tokio::time::sleep;

use super::*;

const LOUNGE: Uuid = Uuid::from_u128(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    /// With the source whose picture it carries.
    Put(u64),
    Delete,
}
use Request::{Delete, Put};

#[derive(Default)]
struct Log {
    /// What was asked, and how many seconds after the start.
    asked: Vec<(u64, Request)>,
    /// What the next requests are answered; then all go through.
    answers: VecDeque<Result<(), ApiError>>,
    /// Requests that wait for [`Fake::answered`].
    slow: bool,
    running: usize,
    frames: usize,
}

/// A server, and a capture whose frames are their source's number.
#[derive(Clone)]
struct Fake {
    start: Instant,
    log: Arc<Mutex<Log>>,
    answered: Arc<Notify>,
}

impl Fake {
    async fn request(&self, request: Request) -> Result<(), ApiError> {
        let slow = {
            let mut log = self.log.lock();
            log.running += 1;
            assert_eq!(log.running, 1, "one request after another");
            log.asked.push((self.start.elapsed().as_secs(), request));
            log.slow
        };
        if slow {
            self.answered.notified().await;
        }
        let mut log = self.log.lock();
        log.running -= 1;
        log.answers.pop_front().unwrap_or(Ok(()))
    }

    fn answer(&self, answers: impl IntoIterator<Item = Result<(), ApiError>>) {
        self.log.lock().answers.extend(answers);
    }

    /// What was asked since the last look.
    fn asked(&self) -> Vec<(u64, Request)> {
        std::mem::take(&mut self.log.lock().asked)
    }
}

impl Transfer for Fake {
    async fn picture(&self, source: u64) -> Option<Vec<u8>> {
        self.log.lock().frames += 1;
        Some(source.to_le_bytes().to_vec())
    }

    async fn put(&self, channel: Uuid, jpeg: Vec<u8>) -> Result<(), ApiError> {
        assert_eq!(channel, LOUNGE);
        let source = u64::from_le_bytes(jpeg.try_into().unwrap());
        self.request(Put(source)).await
    }

    async fn delete(&self, channel: Uuid) -> Result<(), ApiError> {
        assert_eq!(channel, LOUNGE);
        self.request(Delete).await
    }
}

fn refused(status: u16, retry_after: Option<f64>) -> Result<(), ApiError> {
    Err(ApiError::Api {
        status,
        code: "refused".into(),
        message: "refused".into(),
        fields: serde_json::Value::Null,
        retry_after,
        request_id: None,
        scope: None,
        limit: None,
        measure: None,
    })
}

const ON: bool = true;
const OFFERED: bool = true;

/// The sender of a Live about to start, showing source 1.
fn live(on: bool, offered: bool) -> (LivePreview, Fake) {
    let preview = LivePreview::default();
    let fake = Fake {
        start: Instant::now(),
        log: Arc::default(),
        answered: Arc::default(),
    };
    preview.follow(on, offered);
    assert_eq!(preview.new_source(), 1);
    tokio::spawn(run(preview.own.subscribe(), fake.clone()));
    (preview, fake)
}

async fn seconds(n: u64) {
    sleep(Duration::from_secs(n)).await;
}

#[tokio::test(start_paused = true)]
async fn a_picture_goes_out_with_the_live_and_every_minute() {
    let (preview, fake) = live(ON, OFFERED);
    seconds(5).await;
    assert_eq!(fake.asked(), [], "not before the server knows the Live");
    preview.announce(LOUNGE);
    seconds(121).await;
    assert_eq!(fake.asked(), [(5, Put(1)), (65, Put(1)), (125, Put(1))]);
    // Its end takes the picture along: nothing is sent any more.
    preview.ended();
    seconds(300).await;
    assert_eq!(fake.asked(), []);
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_out_with_the_switch_off_or_to_a_server_without_pictures() {
    for (on, offered) in [(!ON, OFFERED), (ON, !OFFERED)] {
        let (preview, fake) = live(on, offered);
        preview.announce(LOUNGE);
        preview.new_source();
        seconds(300).await;
        assert_eq!(fake.asked(), []);
        assert_eq!(fake.log.lock().frames, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn the_switch_takes_effect_during_the_live() {
    let (preview, fake) = live(!ON, OFFERED);
    preview.announce(LOUNGE);
    seconds(10).await;
    preview.follow(ON, OFFERED);
    seconds(20).await;
    assert_eq!(fake.asked(), [(10, Put(1))]);
    fake.answer([refused(500, None)]);
    preview.follow(!ON, OFFERED);
    seconds(300).await;
    assert_eq!(fake.asked(), [(30, Delete), (35, Delete)]);
}

/// Off while a picture is on its way: the removal waits for its answer, so
/// it is the last word.
#[tokio::test(start_paused = true)]
async fn the_removal_comes_after_a_picture_on_its_way() {
    let (preview, fake) = live(ON, OFFERED);
    fake.log.lock().slow = true;
    preview.announce(LOUNGE);
    seconds(1).await;
    preview.follow(!ON, OFFERED);
    seconds(3).await;
    assert_eq!(fake.asked(), [(0, Put(1))]);
    fake.log.lock().slow = false;
    // Also for one that got no answer: it may have arrived.
    fake.answer([Err(ApiError::Decode("cut off".into()))]);
    fake.answered.notify_one();
    seconds(300).await;
    assert_eq!(fake.asked(), [(4, Delete)]);
}

#[tokio::test(start_paused = true)]
async fn another_source_is_shown_at_once() {
    let (preview, fake) = live(ON, OFFERED);
    preview.announce(LOUNGE);
    seconds(20).await;
    preview.new_source();
    seconds(61).await;
    assert_eq!(fake.asked(), [(0, Put(1)), (20, Put(2)), (80, Put(2))]);
}

/// A server that does not take the new source's picture yet loses the old
/// one right away.
#[tokio::test(start_paused = true)]
async fn the_old_source_does_not_stay_while_the_new_one_has_to_wait() {
    let (preview, fake) = live(ON, OFFERED);
    preview.announce(LOUNGE);
    seconds(4).await;
    fake.answer([refused(429, Some(6.0))]);
    preview.new_source();
    seconds(60).await;
    let asked = [(0, Put(1)), (4, Put(2)), (4, Delete), (10, Put(2))];
    assert_eq!(fake.asked(), asked);

    // The same source again: the one there is still right.
    fake.answer([refused(429, Some(6.0))]);
    seconds(13).await;
    assert_eq!(fake.asked(), [(70, Put(2)), (76, Put(2))]);
}

/// The server may hear of the Live a little later: a few more tries, then
/// the next minute's.
#[tokio::test(start_paused = true)]
async fn a_refused_picture_is_tried_again_shortly() {
    let (preview, fake) = live(ON, OFFERED);
    fake.answer((0..6).map(|_| refused(403, None)));
    preview.announce(LOUNGE);
    seconds(66).await;
    let times: Vec<u64> = fake.asked().iter().map(|a| a.0).collect();
    assert_eq!(times, [0, 1, 2, 3, 4, 5, 65]);
}

/// After a reconnect the server knows neither the Live nor its picture.
#[tokio::test(start_paused = true)]
async fn a_live_announced_again_gets_a_new_picture() {
    let (preview, fake) = live(ON, OFFERED);
    preview.announce(LOUNGE);
    seconds(10).await;
    preview.announce(LOUNGE);
    preview.ended();
    seconds(5).await;
    preview.announce(LOUNGE);
    seconds(5).await;
    assert_eq!(fake.asked(), [(0, Put(1)), (15, Put(1))]);
}

/// Only a frame of the source asked for, large enough, is the picture.
#[test]
fn a_frame_of_another_source_is_not_taken() {
    let preview = LivePreview::default();
    let (to, mut frame) = oneshot::channel();
    let small = VideoRequest {
        width: 320,
        height: 0,
        fps: 5,
    };
    assert_eq!(preview.with_still(small), small);
    *preview.still.lock() = Some(Still { source: 2, to });
    let wider = VideoRequest {
        width: 640,
        ..small
    };
    assert_eq!(preview.with_still(small), wider);

    let full = (1920, 1080);
    assert!(!preview.wants(1, (640, 360), full));
    assert!(!preview.wants(2, (320, 180), full));
    assert!(preview.wants(2, (640, 360), full));
    assert!(preview.wants(2, (300, 200), (300, 200)), "a small window");
    preview.give(1, grey(2, 2));
    assert!(frame.try_recv().is_err());
    preview.give(2, grey(2, 2));
    assert!(frame.try_recv().is_ok());
    assert!(!preview.wants(2, (640, 360), full), "one is enough");
}

fn grey(width: u32, height: u32) -> Frame {
    let chroma = (width.div_ceil(2) * height.div_ceil(2)) as usize;
    Frame {
        width,
        height,
        y: vec![126; (width * height) as usize],
        u: vec![128; chroma],
        v: vec![128; chroma],
        stride_y: width,
        stride_u: width.div_ceil(2),
        stride_v: width.div_ceil(2),
        rotation: 0,
        serial: 1,
    }
}

fn decoded(jpeg: &[u8]) -> RgbImage {
    image::load_from_memory(jpeg).unwrap().to_rgb8()
}

#[test]
fn the_picture_fits_the_servers_size_and_is_never_grown() {
    let size = |width, height| decoded(&jpeg(&grey(width, height)).unwrap()).dimensions();
    assert_eq!(size(1920, 1080), (640, 360));
    assert_eq!(size(1000, 2000), (320, 640));
    assert_eq!(size(301, 201), (301, 201));
}

#[test]
fn the_picture_has_the_colours_of_the_screen() {
    let mut frame = grey(16, 16);
    // Red, as BT.601 has it.
    frame.y.fill(81);
    frame.u.fill(90);
    frame.v.fill(240);
    let picture = decoded(&jpeg(&frame).unwrap());
    let [red, green, blue] = picture.get_pixel(8, 8).0;
    assert!(red > 245 && green < 10 && blue < 10, "{red} {green} {blue}");
}

/// Noise does not compress: a smaller picture does it.
#[test]
fn a_busy_picture_still_fits_the_servers_limit() {
    let mut frame = grey(1280, 1280);
    let mut state = 1u32;
    for byte in frame.y.iter_mut().chain(&mut frame.u).chain(&mut frame.v) {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    let bytes = jpeg(&frame).unwrap();
    assert!(bytes.len() <= MAX_BYTES);
    assert!(decoded(&bytes).width() >= 160);
}
