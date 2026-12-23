//! Reply quotes of people the user blocks (GEL-316): folded on a server
//! like the messages, opened one at a time with "Anzeigen", never folded in
//! a DM.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::painted;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";
const DM: &str = "00000000-0000-4000-8000-0000000000e7";
const FOLDED: &str = "Antwort auf eine blockierte Nachricht";
/// What Troll wrote, as the replies quote it.
const QUOTED: &str = "Etwas Gemeines";

/// Message `n` in `channel` by `author`, replying to Troll's older one.
fn reply(n: u8, channel: &str, author: (&str, &str), content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"), "channel_id": channel,
        "author": {"id": author.0, "name": author.1, "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"), "edited_at": null,
        "revision": 0, "created_order": n,
        "reply": {
            "id": "00000000-0000-4000-8000-000000000100", "deleted": false,
            "author": {"id": TROLL, "name": "Troll"}, "excerpt": QUOTED,
        },
    })
}

/// Lena blocks Troll while `blocked` holds. In #allgemein Mia answers
/// him; in their DM Lena does.
fn api(blocked: Arc<AtomicBool>) -> FakeApi {
    FakeApi::with_gateway(true, move |method, path, _| {
        let dm = json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "blocked": blocked.load(Ordering::SeqCst),
            "peer": {"id": TROLL, "name": "Troll", "avatar_url": null},
        });
        match (method, path) {
            ("GET", "/users/me/blocks") => Some(Reply::json(if blocked.load(Ordering::SeqCst) {
                json!([{"id": TROLL, "name": "Troll", "avatar_url": null,
                        "created_at": "2026-11-01T00:00:00Z"}])
            } else {
                json!([])
            })),
            ("GET", "/dms") => Some(Reply::json(json!([dm]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm)),
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let mia = reply(1, ALLGEMEIN, (MIA, "Mia"), "Bin anderer Meinung");
                Some(Reply::json(json!({"messages": [mia], "has_more": false})))
            }
            ("GET", p) if p == format!("/channels/{DM}/messages") => {
                let lena = reply(2, DM, (LENA, "Lena"), "Lass das");
                Some(Reply::json(json!({"messages": [lena], "has_more": false})))
            }
            _ => workspace(method, path),
        }
    })
}

/// The page at `path`, once `text` is drawn.
fn open(api: &FakeApi, path: &str, text: &str) -> Harness {
    let mut harness = launcher(api, path);
    wait_for_label(&mut harness, text);
    wait_until_idle(&mut harness);
    harness
}

/// In #allgemein Mia's quote of Troll reads "Antwort auf eine blockierte
/// Nachricht". "Anzeigen" opens it until the channel is left; back in it,
/// the quote is folded again, and lifting the block shows it.
#[test]
fn a_quote_of_someone_blocked_folds_until_shown() {
    let _config = TempConfig::new("blocks-quote");
    let blocked = Arc::new(AtomicBool::new(true));
    let api = api(blocked.clone());
    let mut h = open(
        &api,
        &format!("/s/{HOME}/c/{ALLGEMEIN}"),
        "Bin anderer Meinung",
    );
    h.get_by_label(FOLDED);
    assert!(!painted(&h, QUOTED));

    click_role(&mut h, Role::Link, "Anzeigen");
    wait_for(&mut h, "the quote", |h| painted(h, QUOTED));
    assert!(h.query_by_label(FOLDED).is_none());

    click(&mut h, "spiele");
    wait_for(&mut h, "#spiele", |h| {
        h.query_by_label("Bin anderer Meinung").is_none()
    });
    click(&mut h, "allgemein");
    wait_for_label(&mut h, "Bin anderer Meinung");
    wait_until_idle(&mut h);
    h.get_by_label(FOLDED);
    assert!(!painted(&h, QUOTED));

    blocked.store(false, Ordering::SeqCst);
    api.gateway.push(json!({"op": "bl"}));
    wait_for(&mut h, "the block lifted", |h| {
        painted(h, QUOTED) && h.query_by_label(FOLDED).is_none()
    });
}

/// In the DM with Troll, whom Lena blocks, her quote of him stays as it
/// is: nothing folds in a DM.
#[test]
fn a_quote_in_a_dm_does_not_fold() {
    let _config = TempConfig::new("blocks-quote-dm");
    let blocked = Arc::new(AtomicBool::new(true));
    let api = api(blocked);
    let h = open(&api, &format!("/d/{DM}"), "Lass das");
    assert!(painted(&h, QUOTED));
    assert!(h.query_by_label(FOLDED).is_none());
}
