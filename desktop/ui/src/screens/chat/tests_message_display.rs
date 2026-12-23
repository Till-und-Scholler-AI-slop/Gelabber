//! "Nachrichtenanzeige" and "Textgröße der Nachrichten" (GEL-240) against
//! the stand-in API.

use egui::accesskit::Role;
use egui_kittest::kittest::{By, NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_node, launcher, wait_for_label, wait_until_idle,
    workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs::{self, MessageDisplay, MessageScale};
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

/// Message `n`, sent `n` minutes into the evening.
fn message(n: u64, author: &str, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": if author == LENA { "Lena" } else { "Jonas" }, "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T{:02}:{:02}:00Z", 16 + n / 60, n % 60),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

fn open(history: Vec<Value>, last: &str) -> (FakeApi, Harness) {
    let api = FakeApi::start(true, move |method, path, _| {
        if path == format!("/channels/{ALLGEMEIN}/messages") && method == "GET" {
            return Some(Reply::json(json!({"messages": history, "has_more": false})));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, last);
    wait_until_idle(&mut harness);
    (api, harness)
}

fn show(harness: &mut Harness, display: MessageDisplay, scale: MessageScale) {
    prefs::update(&harness.ctx, |p| {
        p.message_display = display;
        p.message_scale = scale;
    });
    harness.run_steps(4);
}

/// Where the text that begins with `start` stands.
fn text(harness: &Harness, start: &str) -> egui::Rect {
    let labels = By::new().role(Role::Label).label_contains(start);
    harness.get(labels).rect()
}

fn names(harness: &Harness, name: &str) -> Vec<egui::Rect> {
    let links = harness.query_all_by_role_and_label(Role::Link, name);
    links.map(|link| link.rect()).collect()
}

/// Every message as a screen reader meets it: name, time and text.
fn articles(harness: &Harness) -> Vec<(String, String)> {
    harness
        .query_all(By::new().role(Role::Article))
        .map(|node| {
            let node = node.accesskit_node();
            (
                node.label().unwrap_or_default(),
                node.description().unwrap_or_default(),
            )
        })
        .collect()
}

fn talk() -> Vec<Value> {
    let mut answer = message(12, LENA, "Mit `Code`, **fett** und https://example.com");
    answer["reply"] = json!({
        "id": "00000000-0000-4000-8000-000000000101",
        "author": {"id": JONAS, "name": "Jonas"},
        "excerpt": "Wer ist dabei?",
        "deleted": false,
    });
    answer["reactions"] = json!([{"emoji": "👍", "user_ids": [JONAS]}]);
    let mut edited = message(40, JONAS, "Schluss.");
    edited["edited_at"] = json!("2026-11-05T16:50:00Z");
    vec![
        message(1, JONAS, "Wer ist dabei?"),
        message(2, JONAS, "Ich bringe Chips mit"),
        message(
            3,
            LENA,
            &format!("Ich! {}", "Und noch ein paar Worte. ".repeat(12)),
        ),
        answer,
        message(20, JONAS, "> Zitat zuerst\nund dann Text"),
        message(27, LENA, "```js\nconst a = 1;\n```"),
        message(28, JONAS, "🎉🎉"),
        message(34, LENA, "# Regeln\n- eins\n- zwei"),
        edited,
    ]
}

/// Compact has time, name and text on one line, without the avatar, and a
/// name that still opens the profile beside the text to select; what does
/// not fit on a line follows below it.
#[test]
fn compact_puts_the_name_and_the_text_on_one_line() {
    let _config = TempConfig::new("message-display-compact");
    let (_api, mut h) = open(talk(), "Schluss.(bearbeitet)");
    show(&mut h, MessageDisplay::Compact, MessageScale::Percent100);
    let first = names(&h, "Jonas")[0];
    let line = text(&h, "Wer ist dabei?");
    assert!(
        (first.center().y - line.center().y).abs() < 2.0,
        "{first:?} {line:?}"
    );
    // The text's box leaves the name its room.
    assert!(line.left() > first.right(), "{first:?} {line:?}");
    let quote = text(&h, "Zitat zuerst");
    let above = names(&h, "Jonas")
        .into_iter()
        .rfind(|n| n.top() < quote.top());
    assert!(above.expect("its name").bottom() <= quote.top() + 2.0);

    // Beside a text of several lines, whose box goes on under the name.
    click_node(&mut h, "the name", |h| {
        let link = h.query_all_by_role_and_label(Role::Link, "Lena").next();
        link.map(|link| link.accesskit_node().locate().0)
    });
    wait_for_label(&mut h, "Dein Profil");
}

/// GEL-292: a bot's text leaves room for "Bot" after its name, too.
#[test]
fn compact_leaves_the_bot_label_its_room() {
    let _config = TempConfig::new("message-display-bot");
    let mut from_bot = message(20, JONAS, "Gebaut");
    from_bot["author"]["bot"] = json!(true);
    let (_api, mut h) = open(vec![message(1, JONAS, "Wer baut?"), from_bot], "Gebaut");
    show(&mut h, MessageDisplay::Compact, MessageScale::Percent100);
    let gap = |name: &str, said: &str| text(&h, said).left() - names(&h, name)[0].right();
    let label = {
        let ui = egui::Ui::new(
            h.ctx.clone(),
            egui::Id::unique("bot-label"),
            egui::UiBuilder::new(),
        );
        crate::bot_label::BotLabel::of(&ui, true)
            .expect("a label")
            .width()
    };
    let more = gap("Jonas, Bot", "Gebaut") - gap("Jonas", "Wer baut?");
    assert!((more - label).abs() < 1.0, "{more} {label}");
}

/// A screen reader meets the same messages either way.
#[test]
fn both_displays_read_the_same() {
    let _config = TempConfig::new("message-display-read");
    let (_api, mut h) = open(talk(), "Schluss.(bearbeitet)");
    show(&mut h, MessageDisplay::Compact, MessageScale::Percent100);
    let compact = articles(&h);
    show(&mut h, MessageDisplay::Cozy, MessageScale::Percent100);
    // Only the rows in view are there, and fewer of the taller ones are.
    let cozy = articles(&h);
    assert!(cozy.len() > 4, "{cozy:?}");
    assert!(compact.ends_with(&cozy), "{cozy:?} {compact:?}");
}

/// The size is the text's, its code's and its quotes', not the names'.
#[test]
fn the_text_size_is_the_messages_alone() {
    let _config = TempConfig::new("message-display-size");
    let short = [0, 1, 4, 5].map(|n| talk()[n].clone());
    let (_api, mut h) = open(short.to_vec(), "Ich bringe Chips mit");
    for display in MessageDisplay::ALL {
        let measured = |h: &mut Harness, scale| {
            show(h, display, scale);
            let texts = ["Ich bringe Chips mit", "Zitat zuerst", "const a = 1;"];
            let name = names(h, "Jonas")[0].size();
            (texts.map(|label| text(h, label).size()), name)
        };
        let (normal, name) = measured(&mut h, MessageScale::Percent100);
        for scale in [MessageScale::Percent87, MessageScale::Percent125] {
            let (scaled, same) = measured(&mut h, scale);
            assert_eq!(same, name);
            for (was, now) in normal.iter().zip(scaled) {
                let wide = now.x / was.x / scale.factor();
                let high = now.y / was.y / scale.factor();
                assert!(
                    (wide - 1.0).abs() < 0.03,
                    "{display:?} {scale:?} {was} {now}"
                );
                assert!(
                    (high - 1.0).abs() < 0.03,
                    "{display:?} {scale:?} {was} {now}"
                );
            }
        }
    }
}

/// The message on top stays where it is while every row changes its height.
#[test]
fn a_choice_keeps_the_readers_place() {
    let _config = TempConfig::new("message-display-place");
    const NEWEST: &str = "Nachricht 52";
    let long = |n: u64| "und so weiter ".repeat((n as usize % 4) * 12);
    let history = (1..=52)
        .map(|n| {
            let who = if n % 3 == 0 { LENA } else { JONAS };
            message(n, who, format!("Nachricht {n} {}", long(n)).trim())
        })
        .collect();
    let (_api, mut h) = open(history, NEWEST);
    show(&mut h, MessageDisplay::Cozy, MessageScale::Percent100);
    let over = h.get_by_label(NEWEST).rect().center();
    h.event(egui::Event::PointerMoved(over));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 900.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(30);
    // The second row in view: of the first only the end may show.
    let rows = h.query_all(By::new().role(Role::Article));
    let row = rows.into_iter().nth(1).expect("a row in view");
    let said = row.accesskit_node().description().expect("its text");
    let top = |h: &Harness| {
        let mut rows = h.query_all(By::new().role(Role::Article));
        let row = rows.find(|row| row.accesskit_node().description().as_ref() == Some(&said));
        row.expect("the row stays in view").rect().top()
    };
    let before = top(&h);
    for (display, scale) in [
        (MessageDisplay::Compact, MessageScale::Percent100),
        (MessageDisplay::Compact, MessageScale::Percent125),
        (MessageDisplay::Cozy, MessageScale::Percent100),
    ] {
        show(&mut h, display, scale);
        // Only the row above it may have pushed it, by its own change.
        let moved = (top(&h) - before).abs();
        assert!(moved < 60.0, "{display:?} {scale:?}: {moved}");
    }
}
