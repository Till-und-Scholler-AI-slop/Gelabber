//! Several members at once and what a ban does not stop (GEL-121),
//! against the stand-in API: the selection on the member rows, the bulk
//! ban, kick and role assignment, the v0.19 gate, the ban section's hint
//! and "Alle aktiven Einladungslinks widerrufen".

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, LENA, MODERATION, Reply, STAMMGAESTE, click_last, click_node, click_role, id_of,
    launcher, lena, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// Writes with their bodies, as `METHOD /path`.
type Sent = Arc<Mutex<Vec<(String, String)>>>;

const BEN: &str = "00000000-0000-4000-8000-000000000041";
const JONAS: &str = "00000000-0000-4000-8000-000000000042";
const KAI: &str = "00000000-0000-4000-8000-000000000043";
const MIA: &str = "00000000-0000-4000-8000-000000000044";

/// How Lena stands on Wohnzimmer.
#[derive(Clone, Copy)]
enum Lena {
    /// The owner, with every right.
    Owner,
    /// A member holding Moderation (`moderate_members`), as Jonas does;
    /// Ben owns the server.
    Moderator,
}

fn member(id: &str, name: &str, role: &str, roles: Value) -> Value {
    json!({
        "user_id": id, "name": name, "avatar_url": null,
        "joined_at": "2026-02-01T00:00:00Z", "status_text": null,
        "accent_color": null, "avatar_decoration": null,
        "role": role, "role_ids": roles
    })
}

/// Wohnzimmer on a server of `version` with Jonas (Moderation), Kai and
/// Mia. The bulk routes refuse Kai; the ban list holds Tom once `banned`
/// has someone; two links are active.
fn api(version: &'static str, lena_is: Lena, sent: Sent) -> FakeApi {
    FakeApi::start(true, move |method, path, body| {
        let base = format!("/servers/{HOME}");
        let write = || {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
        };
        let (role, owner, permissions) = match lena_is {
            Lena::Owner => (
                "owner",
                LENA,
                json!(["manage_server", "moderate_members", "create_invites"]),
            ),
            Lena::Moderator => ("member", BEN, json!(["moderate_members"])),
        };
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": version
            }))),
            ("GET", "/servers") => {
                let mut reply = workspace(method, path)?;
                reply.body[0]["role"] = json!(role);
                reply.body[0]["owner_id"] = json!(owner);
                reply.body[0]["permissions"] = permissions;
                Some(reply)
            }
            ("GET", p) if p == base => {
                let mut reply = workspace(method, path)?;
                reply.body["role"] = json!(role);
                reply.body["owner_id"] = json!(owner);
                reply.body["permissions"] = permissions;
                let members = match lena_is {
                    Lena::Owner => vec![member(LENA, "Lena", "owner", json!([]))],
                    Lena::Moderator => vec![
                        member(BEN, "Ben", "owner", json!([])),
                        member(LENA, "Lena", "member", json!([MODERATION])),
                    ],
                };
                let others = [
                    member(JONAS, "Jonas", "member", json!([MODERATION])),
                    member(KAI, "Kai", "member", json!([])),
                    member(MIA, "Mia", "member", json!([])),
                ];
                reply.body["members"] =
                    json!(members.into_iter().chain(others).collect::<Vec<_>>());
                Some(reply)
            }
            ("POST", p) if p == format!("{base}/bans") => {
                write();
                Some(Reply::json(json!({"banned": [MIA], "refused": [KAI]})))
            }
            ("POST", p) if p == format!("{base}/kicks") => {
                write();
                Some(Reply::json(json!({"kicked": [MIA], "refused": []})))
            }
            ("POST", p) if p.starts_with("/roles/") => {
                write();
                Some(Reply::json(
                    json!({"role_id": STAMMGAESTE, "user_ids": [KAI, MIA]}),
                ))
            }
            ("GET", p) if p == format!("{base}/bans") => Some(Reply::json(json!([{
                "user_id": "00000000-0000-4000-8000-000000000049", "name": "Tom",
                "avatar_url": null, "banned_by": LENA, "banned_by_name": "Lena",
                "banned_at": "2026-12-01T12:00:00Z", "reason": null
            }]))),
            ("GET", p) if p == format!("{base}/invites") => {
                let invite = |code: &str| {
                    json!({
                        "code": code, "server_id": HOME, "created_by": LENA,
                        "creator_name": "Lena", "creator_avatar_url": null, "uses": 0,
                        "max_uses": null, "expires_at": null,
                        "created_at": "2026-12-01T10:00:00Z"
                    })
                };
                Some(Reply::json(json!([invite("abc123"), invite("xyz789")])))
            }
            ("DELETE", p) if p.starts_with("/invites/") => {
                write();
                Some(Reply::status(204, Value::Null))
            }
            _ => workspace(method, path),
        }
    })
}

/// The settings at Mitglieder, once the rows are in.
fn members_page(api: &FakeApi) -> Harness {
    let mut harness = launcher(api, &format!("/s/{HOME}/settings"));
    harness.set_size(egui::vec2(1280.0, 1400.0));
    wait_for_label(&mut harness, "Aktionen für Mia");
    click_role(&mut harness, Role::Link, "Mitglieder");
    wait_until_idle(&mut harness);
    harness
}

fn has_box(harness: &Harness, name: &str) -> bool {
    harness
        .query_by_role_and_label(Role::CheckBox, &format!("{name} auswählen"))
        .is_some()
}

fn sent_to(sent: &Sent, line: &str) -> Option<Value> {
    sent.lock()
        .iter()
        .find(|(l, _)| l == line)
        .and_then(|(_, b)| serde_json::from_str(b).ok())
}

/// A moderator selects only who ranks below them, as the row's menu
/// follows; "Sperren" asks once for all of them, with the single ban's
/// fields, and sends one call. The selection clears; whom the server
/// refused is named.
#[test]
fn a_moderator_bans_the_members_selected_in_one_call() {
    let _config = TempConfig::new("bulk-ban");
    let sent = Sent::default();
    let api = api("0.20.0", Lena::Moderator, sent.clone());
    let mut harness = members_page(&api);
    // The owner, oneself and Jonas, who holds the same role: no box.
    for name in ["Ben", "Lena", "Jonas"] {
        assert!(!has_box(&harness, name), "{name}");
    }
    click_role(&mut harness, Role::CheckBox, "Kai auswählen");
    click_role(&mut harness, Role::CheckBox, "Mia auswählen");
    wait_for_label(&mut harness, "2 ausgewählt");
    // Without manage_server, no role assignment.
    assert!(harness.query_by_label("Rollen zuweisen").is_none());
    click_role(&mut harness, Role::Button, "Sperren");
    wait_for_label(&mut harness, "2 Mitglieder sperren");
    harness.get_by_label("Kai, Mia");
    harness
        .query_all_by_label("Grund (optional)")
        .find(|n| n.accesskit_node().role() == Role::TextInput)
        .expect("the reason field");
    harness.get_by_label("Nachrichten löschen");
    click_last(&mut harness, Role::Button, "Sperren");
    let line = format!("POST /servers/{HOME}/bans");
    wait_for(&mut harness, "the bulk ban", |_| api.saw(&line));
    assert_eq!(
        sent_to(&sent, &line),
        Some(json!({"user_ids": [KAI, MIA], "delete_messages_seconds": 0}))
    );
    wait_for_label(&mut harness, "Nicht möglich bei: Kai");
    assert!(harness.query_by_label("2 ausgewählt").is_none());
}

/// "Entfernen" asks "{n} Mitglieder entfernen" and sends one kick call
/// with the reason; "Auswahl aufheben" clears without asking.
#[test]
fn the_selection_is_removed_in_one_call_or_cleared() {
    let _config = TempConfig::new("bulk-kick");
    let sent = Sent::default();
    let api = api("0.20.0", Lena::Moderator, sent.clone());
    let mut harness = members_page(&api);
    click_role(&mut harness, Role::CheckBox, "Kai auswählen");
    wait_for_label(&mut harness, "1 ausgewählt");
    click_role(&mut harness, Role::Button, "Auswahl aufheben");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("1 ausgewählt").is_none());
    click_role(&mut harness, Role::CheckBox, "Mia auswählen");
    click_role(&mut harness, Role::Button, "Entfernen");
    wait_for_label(&mut harness, "1 Mitglied entfernen");
    let field = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
        h.query_all_by_label("Grund (optional)")
            .find(|n| n.accesskit_node().role() == Role::TextInput)
            .map(id_of)
    };
    click_node(&mut harness, "the reason field", field);
    harness
        .query_all_by_label("Grund (optional)")
        .find(|n| n.accesskit_node().role() == Role::TextInput)
        .expect("the reason field")
        .type_text("Spam");
    harness.run_steps(2);
    // A kick deletes no messages.
    assert!(harness.query_by_label("Nachrichten löschen").is_none());
    click_last(&mut harness, Role::Button, "Entfernen");
    let line = format!("POST /servers/{HOME}/kicks");
    wait_for(&mut harness, "the bulk kick", |_| api.saw(&line));
    assert_eq!(
        sent_to(&sent, &line),
        Some(json!({"user_ids": [MIA], "reason": "Spam"}))
    );
    wait_for(&mut harness, "the selection to clear", |h| {
        h.query_by_label("1 ausgewählt").is_none()
    });
    assert!(harness.query_by_label("Nicht möglich bei: Mia").is_none());
}

/// A v0.19 server takes no bulk ban or kick: the bar offers only the role
/// assignment, which gives one role to everyone selected in one call.
#[test]
fn a_v0_19_server_offers_only_the_role_assignment() {
    let _config = TempConfig::new("bulk-assign");
    let sent = Sent::default();
    let api = api("0.19.0", Lena::Owner, sent.clone());
    let mut harness = members_page(&api);
    assert!(!has_box(&harness, "Lena"), "the owner herself");
    click_role(&mut harness, Role::CheckBox, "Kai auswählen");
    click_role(&mut harness, Role::CheckBox, "Mia auswählen");
    wait_for_label(&mut harness, "2 ausgewählt");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Sperren")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Entfernen")
            .is_none()
    );
    click_role(&mut harness, Role::Button, "Rollen zuweisen");
    wait_for_label(&mut harness, "Zuweisen");
    // The first role the owner may give: Moderation.
    click_role(&mut harness, Role::Button, "Zuweisen");
    let line = format!("POST /roles/{MODERATION}/members");
    wait_for(&mut harness, "the role assignment", |_| api.saw(&line));
    assert_eq!(
        sent_to(&sent, &line),
        Some(json!({"add": [KAI, MIA], "remove": []}))
    );
    wait_for(&mut harness, "the selection to clear", |h| {
        h.query_by_label("2 ausgewählt").is_none()
    });
    assert!(!api.saw(&format!("POST /servers/{HOME}/bans")));
}

/// The ban section says what a ban does not stop; while someone is banned
/// the owner revokes every active link after asking, and is told how many.
#[test]
fn the_ban_section_explains_and_revokes_every_link() {
    let _config = TempConfig::new("bans-revoke-all");
    let sent = Sent::default();
    let api = api("0.20.0", Lena::Owner, sent.clone());
    let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
    harness.set_size(egui::vec2(1280.0, 1400.0));
    wait_for_label(&mut harness, "Entsperren");
    click_role(&mut harness, Role::Link, "Sperren");
    wait_until_idle(&mut harness);
    harness.get_by_label(
        "Eine Sperre gilt für das Konto. Gelabber speichert dafür keine IP-Adressen oder \
         Gerätedaten. Mit einem zweiten Konto kann jemand über einen noch gültigen \
         Einladungslink wieder beitreten.",
    );
    click_role(
        &mut harness,
        Role::Button,
        "Alle aktiven Einladungslinks widerrufen",
    );
    wait_for_label(&mut harness, "Alle aktiven Einladungslinks widerrufen?");
    harness.get_by_label("Wer einen dieser Links hat, kann damit nicht mehr beitreten.");
    click_last(&mut harness, Role::Button, "Widerrufen");
    wait_for_label(&mut harness, "2 Einladungslinks widerrufen");
    for code in ["abc123", "xyz789"] {
        assert!(api.saw(&format!("DELETE /invites/{code}")), "{code}");
    }
}

/// A moderator without `manage_server` reads the hint but has no way to
/// revoke links, which only managers list.
#[test]
fn only_managers_revoke_the_links() {
    let _config = TempConfig::new("bans-revoke-moderator");
    let api = api("0.20.0", Lena::Moderator, Sent::default());
    let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
    wait_for_label(&mut harness, "Entsperren");
    harness.get_by_label_contains("Eine Sperre gilt für das Konto.");
    assert!(
        harness
            .query_by_label("Alle aktiven Einladungslinks widerrufen")
            .is_none()
    );
}
