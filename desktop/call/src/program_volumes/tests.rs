use super::*;
use std::collections::HashMap;
use std::sync::Arc;

/// The system's side: programs playing, and the volume it keeps under a
/// name of each for the next stream, as Windows and WirePlumber do.
#[derive(Default)]
struct System {
    playing: Vec<Stream>,
    kept: HashMap<String, Vec<f32>>,
    /// Sets still on their way; as many looks at a volume miss them.
    delay: u32,
    on_the_way: Vec<(String, Vec<f32>, u32)>,
    /// So many of the next sets are taken and never arrive.
    loses: u32,
    /// Every volume anyone set, and the file's text just before.
    file: PathBuf,
    written_first: bool,
    sets: u32,
    next: u32,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<System>>);

impl Programs for Fake {
    fn list(&mut self) -> Option<Vec<Stream>> {
        Some(self.0.lock().unwrap().playing.clone())
    }

    fn volumes(&mut self, stream: &str) -> Option<Vec<f32>> {
        let mut system = self.0.lock().unwrap();
        let arrived: Vec<_> = system
            .on_the_way
            .extract_if(.., |(.., looks)| {
                *looks -= 1;
                *looks == 0
            })
            .collect();
        for (id, volumes, _) in arrived {
            system.arrive(&id, volumes);
        }
        let playing = system.playing.iter().find(|s| s.id == stream)?;
        Some(playing.volumes.clone())
    }

    fn set(&mut self, stream: &str, volumes: &[f32]) -> bool {
        let mut system = self.0.lock().unwrap();
        system.sets += 1;
        system.written_first &= system.file.exists();
        if !system.playing.iter().any(|s| s.id == stream) {
            return false;
        }
        if system.loses > 0 {
            system.loses -= 1;
        } else if system.delay == 0 {
            system.arrive(stream, volumes.to_vec());
        } else {
            let looks = system.delay;
            let way = (stream.to_owned(), volumes.to_vec(), looks);
            system.on_the_way.push(way);
        }
        true
    }
}

impl System {
    fn arrive(&mut self, id: &str, volumes: Vec<f32>) {
        if let Some(stream) = self.playing.iter_mut().find(|s| s.id == id) {
            self.kept.insert(stream.kept_as.clone(), volumes.clone());
            stream.volumes = volumes;
        }
    }
}

/// A run of the app on a system, with a clock of its own.
struct Run {
    system: Arc<Mutex<System>>,
    lowering: Lowering<Fake>,
    now: Instant,
    file: PathBuf,
}

fn speech(db: u8) -> Wanted {
    Wanted {
        db,
        ..Wanted::default()
    }
}

impl Run {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gel-263-{name}-{}", uuid::Uuid::new_v4()));
        let file = dir.join("program-volumes.json");
        let system = Arc::new(Mutex::new(System {
            file: file.clone(),
            written_first: true,
            ..System::default()
        }));
        let now = Instant::now();
        Self {
            lowering: Lowering::new(Fake(system.clone()), file.clone(), now),
            system,
            now,
            file,
        }
    }

    /// `program` plays at the volume the system kept for it, else at
    /// `volumes`. Returns the stream.
    fn plays(&self, program: &str, volumes: &[f32]) -> String {
        self.plays_as(program, program, volumes)
    }

    /// The same with the volume kept under another name than the program's.
    fn plays_as(&self, program: &str, kept_as: &str, volumes: &[f32]) -> String {
        let mut system = self.system.lock().unwrap();
        system.next += 1;
        let id = format!("{program}#{}", system.next);
        let kept = system.kept.get(kept_as).cloned();
        system.playing.push(Stream {
            id: id.clone(),
            apps: vec![program.to_owned(), format!("parent of {program}")],
            kept_as: kept_as.to_owned(),
            volumes: kept.unwrap_or_else(|| volumes.to_vec()),
        });
        id
    }

    fn closes(&self, stream: &str) {
        let mut system = self.system.lock().unwrap();
        system.playing.retain(|s| s.id != stream);
    }

    fn person_sets(&self, stream: &str, volumes: &[f32]) {
        let mut system = self.system.lock().unwrap();
        system.arrive(stream, volumes.to_vec());
    }

    fn volumes(&self, stream: &str) -> Vec<f32> {
        let system = self.system.lock().unwrap();
        let playing = system.playing.iter().find(|s| s.id == stream);
        playing.expect("it plays").volumes.clone()
    }

    /// The app runs for `millis` while the call wants `wanted`.
    fn passes(&mut self, millis: u64, wanted: &Wanted) {
        let end = self.now + Duration::from_millis(millis);
        while self.now < end {
            let wait = self.lowering.step(self.now, wanted);
            self.now = (self.now + wait.unwrap_or(Duration::MAX / 4)).min(end);
        }
    }

    /// The app is gone without a word and starts again.
    fn crashes(&mut self) {
        self.lowering = Lowering::new(Fake(self.system.clone()), self.file.clone(), self.now);
    }

    fn file_text(&self) -> Option<String> {
        std::fs::read_to_string(&self.file).ok()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.file.parent().expect("a directory"));
    }
}

fn db(from: f32, to: f32) -> f32 {
    20.0 * (to / from).log10()
}

/// GEL-263: down quickly while someone speaks, up slowly after a pause, and
/// then exactly the volume it was, for each channel.
#[test]
fn a_program_goes_down_for_speech_and_comes_back_exactly_after_it() {
    let mut run = Run::new("speech");
    let game = run.plays("game.exe", &[0.837_291, 0.4]);
    run.passes(100, &speech(12));
    for (from, to) in [0.837_291, 0.4].into_iter().zip(run.volumes(&game)) {
        assert!((db(from, to) + 12.0).abs() < 0.01, "{} dB", db(from, to));
    }
    run.passes(400, &speech(0));
    assert!(
        db(0.4, run.volumes(&game)[1]) < -11.9,
        "a short pause changes nothing"
    );
    run.passes(300, &speech(0));
    let part = db(0.4, run.volumes(&game)[1]);
    assert!((-11.5..-2.0).contains(&part), "on the way back: {part} dB");
    run.passes(2_000, &speech(0));
    assert_eq!(run.volumes(&game), [0.837_291, 0.4]);
    assert_eq!(run.file_text(), None, "nothing left to undo");
}

/// GEL-263: a system that takes its time to change a volume (PipeWire) does
/// not look like a person who changed it.
#[test]
fn a_volume_that_arrives_late_is_still_ours() {
    let mut run = Run::new("late");
    run.system.lock().unwrap().delay = 5;
    let game = run.plays("game", &[0.7, 0.7]);
    run.passes(1_000, &speech(18));
    assert!((db(0.7, run.volumes(&game)[0]) + 18.0).abs() < 0.01);
    run.passes(4_000, &speech(0));
    assert_eq!(run.volumes(&game), [0.7, 0.7]);
    assert_eq!(run.file_text(), None);
}

/// GEL-263: nor does one that arrives after the fade turned round, because
/// someone speaks again on the way up or a call ends on the way down.
#[test]
fn a_volume_that_arrives_after_the_fade_turned_is_still_ours() {
    let turns = (500..900).step_by(10).map(|ms| (500, ms, speech(0)));
    let ends = (10..80).step_by(5).map(|ms| (ms, 1, Wanted::NOTHING));
    for (down, up, wanted) in turns.chain(ends) {
        let mut run = Run::new("turned");
        run.system.lock().unwrap().delay = 5;
        let game = run.plays("game", &[0.7]);
        run.passes(down, &speech(12));
        run.passes(up, &wanted);
        run.passes(1_500, &speech(12));
        let lowered = db(0.7, run.volumes(&game)[0]);
        let when = format!("{down} ms down, {up} ms up");
        assert!((lowered + 12.0).abs() < 0.01, "{lowered} dB, {when}");
        assert!(run.file_text().is_some(), "not forgotten, {when}");
        run.passes(4_000, &speech(0));
        assert_eq!(run.volumes(&game), [0.7], "{when}");
        assert_eq!(run.file_text(), None, "{when}");
    }
}

/// GEL-263: PipeWire took a volume in CI that never arrived. The app sets it
/// again, whether on the way down, back up or at the end of the call.
#[test]
fn a_volume_that_never_arrives_is_set_again() {
    let mut run = Run::new("lost");
    let game = run.plays("game", &[0.7]);
    let lose = |run: &Run| run.system.lock().unwrap().loses = u32::MAX;
    let recover = |run: &Run| run.system.lock().unwrap().loses = 0;

    lose(&run);
    run.passes(500, &speech(12));
    assert_eq!(run.volumes(&game), [0.7], "all lost");
    recover(&run);
    run.passes(1_500, &speech(12));
    let lowered = db(0.7, run.volumes(&game)[0]);
    assert!((lowered + 12.0).abs() < 0.01, "{lowered} dB");

    lose(&run);
    run.passes(3_000, &speech(0));
    recover(&run);
    run.passes(1_500, &speech(0));
    assert_eq!(run.volumes(&game), [0.7], "back after a pause");

    run.passes(500, &speech(12));
    lose(&run);
    run.passes(1, &Wanted::NOTHING);
    recover(&run);
    assert!(run.file_text().is_some(), "not forgotten");
    run.passes(1_500, &Wanted::NOTHING);
    assert_eq!(run.volumes(&game), [0.7], "back after the call");
    assert_eq!(run.file_text(), None);
}

/// GEL-263: the end of the call needs no pause and no fade.
#[test]
fn the_end_of_the_call_brings_every_volume_back_at_once() {
    let mut run = Run::new("end");
    let game = run.plays("game.exe", &[0.6]);
    let music = run.plays("music.exe", &[0.25]);
    run.passes(500, &speech(18));
    run.passes(1, &Wanted::NOTHING);
    assert_eq!(run.volumes(&game), [0.6]);
    assert_eq!(run.volumes(&music), [0.25]);
    assert_eq!(run.file_text(), None);
}

/// GEL-263: the originals are in the file before the first volume changes,
/// and nothing else is; the next start after a crash undoes the lowering
/// from it, wherever the fade was.
#[test]
fn the_start_after_a_crash_brings_every_volume_back() {
    let mut run = Run::new("crash");
    let game = run.plays("game.exe", &[0.6]);
    let music = run.plays("music.exe", &[0.25, 0.3]);
    run.passes(15, &speech(18));
    assert!(run.system.lock().unwrap().written_first);
    assert_eq!(
        run.file_text().as_deref(),
        Some(
            r#"[{"kept_as":12890678230755901353,"volumes":[0.6]},{"kept_as":5035260717546026346,"volumes":[0.25,0.3]}]"#
        ),
        "no name a system keeps a volume under is written down"
    );
    assert_ne!(run.volumes(&game), [0.6], "lowered");
    run.crashes();
    run.passes(1, &Wanted::NOTHING);
    assert_eq!(run.volumes(&game), [0.6]);
    assert_eq!(run.volumes(&music), [0.25, 0.3]);
    assert_eq!(run.file_text(), None);
}

/// GEL-263: a program closed while lowered comes back with the lowered
/// volume the system kept for it. It is put right when it plays again, in
/// this run or the next.
#[test]
fn a_program_closed_while_lowered_is_put_right_when_it_plays_again() {
    for crash in [false, true] {
        let mut run = Run::new("closed");
        let game = run.plays("game.exe", &[0.6]);
        let music = run.plays("music.exe", &[0.25]);
        run.passes(500, &speech(12));
        run.closes(&game);
        run.passes(1_000, &speech(12));
        run.passes(10, &Wanted::NOTHING);
        assert_eq!(run.volumes(&music), [0.25]);
        if crash {
            run.crashes();
            run.passes(10, &Wanted::NOTHING);
        }
        let game = run.plays("game.exe", &[]);
        assert!(run.volumes(&game)[0] < 0.2, "the system kept it lowered");
        run.passes(6_000, &Wanted::NOTHING);
        assert_eq!(run.volumes(&game), [0.6], "after a crash: {crash}");
        assert_eq!(run.file_text(), None);
    }
}

/// GEL-263: nor does another program on the same binary (Wine, a shared
/// Electron) make the app forget the closed one, wherever its own volume is
/// and whether it played before or starts meanwhile.
#[test]
fn a_closed_program_is_put_right_next_to_another_on_its_binary() {
    for other_at in [0.6, 0.3, 0.0] {
        for (before, crash) in [(true, false), (false, false), (true, true), (false, true)] {
            let when = format!("other at {other_at}, before: {before}, crash: {crash}");
            let mut run = Run::new("binary");
            let starts = |run: &Run| run.plays_as("wine", "launcher", &[other_at]);
            let mut other = before.then(|| starts(&run));
            let game = run.plays_as("wine", "game", &[0.6]);
            run.passes(500, &speech(12));
            run.closes(&game);
            run.passes(1_000, &speech(12));
            let other = other.get_or_insert_with(|| starts(&run)).clone();
            run.passes(1_000, &speech(12));
            run.passes(10, &Wanted::NOTHING);
            if crash {
                run.crashes();
            }
            run.passes(6_000, &Wanted::NOTHING);
            assert_eq!(run.volumes(&other), [other_at], "{when}");
            let game = run.plays_as("wine", "game", &[]);
            assert!(run.volumes(&game)[0] < 0.2, "kept lowered, {when}");
            run.passes(6_000, &Wanted::NOTHING);
            assert_eq!(run.volumes(&game), [0.6], "{when}");
            assert_eq!(run.file_text(), None, "{when}");
        }
    }
}

/// GEL-263: a silent stream the system keeps under the closed one's name
/// played before, so its volume does not say what is kept.
#[test]
fn a_closed_program_is_put_right_next_to_a_silent_one_of_its_name() {
    for crash in [false, true] {
        let mut run = Run::new("silent");
        run.plays_as("browser", "Chromium", &[0.0]);
        let tab = run.plays_as("browser", "Chromium", &[0.6]);
        run.passes(500, &speech(12));
        run.closes(&tab);
        run.passes(1_000, &speech(12));
        if crash {
            run.crashes();
        }
        run.passes(6_000, &Wanted::NOTHING);
        let tab = run.plays_as("browser", "Chromium", &[]);
        assert!(run.volumes(&tab)[0] < 0.2, "the system kept it lowered");
        run.passes(6_000, &Wanted::NOTHING);
        assert_eq!(run.volumes(&tab), [0.6], "after a crash: {crash}");
        assert_eq!(run.file_text(), None);
    }
}

/// GEL-263: a program on another binary under the same name ("Chromium")
/// that starts during speech gets the lowered volume from the system. That
/// is not its original.
#[test]
fn another_program_of_the_same_name_does_not_stay_lowered() {
    for first_closes in [false, true] {
        let mut run = Run::new("name");
        let first = run.plays_as("chat", "Chromium", &[0.6]);
        run.passes(500, &speech(12));
        if first_closes {
            run.closes(&first);
        }
        let second = run.plays_as("music", "Chromium", &[]);
        assert!(run.volumes(&second)[0] < 0.2, "the system gives it that");
        run.passes(1_000, &speech(12));
        let lowered = db(0.6, run.volumes(&second)[0]);
        assert!((lowered + 12.0).abs() < 0.01, "{lowered} dB, not twice");
        run.passes(3_000, &speech(0));
        assert_eq!(run.volumes(&second), [0.6], "first closed: {first_closes}");
        assert_eq!(run.file_text(), None);
    }
}

/// GEL-263: one that plays again while someone still speaks goes back to its
/// volume from before, not to the lowered one.
#[test]
fn a_program_that_plays_again_during_speech_keeps_its_original() {
    let mut run = Run::new("again");
    let game = run.plays("game.exe", &[0.6]);
    run.passes(500, &speech(12));
    run.closes(&game);
    let game = run.plays("game.exe", &[]);
    run.passes(1_000, &speech(12));
    assert!((db(0.6, run.volumes(&game)[0]) + 12.0).abs() < 0.01);
    run.passes(3_000, &speech(0));
    assert_eq!(run.volumes(&game), [0.6]);
    assert_eq!(run.file_text(), None);
}

/// GEL-263: whoever moves a program's volume meanwhile keeps their value,
/// also over a crash; the next speech lowers from there.
#[test]
fn a_volume_the_person_changed_is_theirs() {
    let mut run = Run::new("person");
    let game = run.plays("game.exe", &[0.6]);
    run.passes(500, &speech(12));
    run.person_sets(&game, &[0.4]);
    run.passes(1_000, &speech(12));
    assert_eq!(run.volumes(&game), [0.4], "not lowered again");
    run.passes(3_000, &speech(0));
    assert_eq!(run.volumes(&game), [0.4]);
    run.passes(500, &speech(6));
    assert!((db(0.4, run.volumes(&game)[0]) + 6.0).abs() < 0.01);
    run.crashes();
    run.person_sets(&game, &[0.5]);
    run.passes(10, &Wanted::NOTHING);
    assert_eq!(run.volumes(&game), [0.5]);
    run.closes(&game);
    run.passes(6_000, &Wanted::NOTHING);
    let game = run.plays("game.exe", &[]);
    run.passes(6_000, &Wanted::NOTHING);
    assert_eq!(run.volumes(&game), [0.5], "and for its next stream");
    assert_eq!(run.file_text(), None);
}

/// GEL-263: the program whose sound goes into the own Live stays as it is,
/// also when it goes there while lowered; so does one that is silent.
#[test]
fn a_program_in_the_own_live_keeps_its_volume() {
    let mut run = Run::new("live");
    let game = run.plays("game.exe", &[0.6]);
    let music = run.plays("music.exe", &[0.5]);
    let off = run.plays("off.exe", &[0.0]);
    let live = |spared: &str| Wanted {
        spared: Some(spared.to_owned()),
        ..speech(12)
    };
    run.passes(500, &live("game.exe"));
    assert_eq!(run.volumes(&game), [0.6]);
    assert!(run.volumes(&music)[0] < 0.2);
    assert_eq!(run.volumes(&off), [0.0]);
    run.passes(1, &live("parent of music.exe"));
    assert_eq!(run.volumes(&music), [0.5]);
    run.passes(600, &live("parent of music.exe"));
    assert!(run.volumes(&game)[0] < 0.2);
}

/// GEL-263: without a file for the originals nothing is lowered.
#[test]
fn nothing_is_lowered_that_a_crash_could_not_undo() {
    let mut run = Run::new("no-file");
    std::fs::create_dir_all(&run.file).unwrap();
    std::fs::write(run.file.join("in the way"), "").unwrap();
    let game = run.plays("game.exe", &[0.6]);
    run.passes(1_000, &speech(18));
    assert_eq!(run.volumes(&game), [0.6]);
    assert_eq!(run.system.lock().unwrap().sets, 0);
}

/// GEL-263: the end of the app waits for the volumes, and not for long.
#[test]
fn the_end_of_the_app_brings_every_volume_back() {
    let run = Run::new("close");
    let game = run.plays("game.exe", &[0.6]);
    let Run { system, file, .. } = &run;
    let (sender, messages) = mpsc::channel();
    let lowering = Lowering::new(Fake(system.clone()), file.clone(), Instant::now());
    let thread = std::thread::spawn(move || super::run(lowering, &messages));
    sender.send(Message::Want(speech(18))).unwrap();
    while run.volumes(&game) == [0.6] {
        std::thread::yield_now();
    }
    let (back, answer) = mpsc::channel();
    sender.send(Message::Close(back)).unwrap();
    answer.recv().expect("the volumes are back");
    assert_eq!(run.volumes(&game), [0.6]);
    thread.join().unwrap();
}
