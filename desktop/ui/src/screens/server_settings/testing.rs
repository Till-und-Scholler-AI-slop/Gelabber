//! The stand-in servers the tests of the settings share.

use std::collections::HashMap;
use std::sync::Arc;

/// Where the page `id` of Wohnzimmer's settings is.
pub(super) fn at(id: &str) -> String {
    format!(
        "/s/{}/settings#server-settings-{id}",
        crate::app::testkit::HOME
    )
}

pub(super) const JONAS: &str = "00000000-0000-4000-8000-000000000042";

/// Wohnzimmer with Jonas as a member; bans and invites as `banned` says.
pub(super) fn with_jonas(
    banned: Arc<std::sync::atomic::AtomicBool>,
    invites: Arc<std::sync::atomic::AtomicUsize>,
) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static {
    use crate::app::testkit::{HOME, LENA, Reply, workspace};
    use serde_json::{Value, json};
    use std::sync::atomic::Ordering;
    move |method, path, body| {
        let base = format!("/servers/{HOME}");
        let is_banned = banned.load(Ordering::SeqCst);
        match method {
            "POST" if path == format!("{base}/ban") => {
                assert!(body.contains(JONAS));
                // The ban takes a moment, as a real one can.
                std::thread::sleep(std::time::Duration::from_millis(300));
                banned.store(true, Ordering::SeqCst);
                Some(Reply::json(Value::Null))
            }
            "GET" if path == format!("{base}/bans") => {
                let list = if is_banned {
                    json!([{
                        "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                        "banned_by": LENA, "banned_at": "2026-01-02T00:00:00Z"
                    }])
                } else {
                    json!([])
                };
                Some(Reply::json(list))
            }
            "GET" if path == format!("{base}/invites") => {
                invites.fetch_add(1, Ordering::SeqCst);
                Some(Reply::json(json!([])))
            }
            // The owner holds every flag, moderate_members too.
            "GET" if path == "/servers" => {
                let mut reply = workspace(method, path)?;
                if let Some(perms) = reply.body[0]["permissions"].as_array_mut() {
                    perms.push(json!("moderate_members"));
                }
                Some(reply)
            }
            "GET" if path == base => {
                let mut reply = workspace(method, path)?;
                if let Some(perms) = reply.body["permissions"].as_array_mut() {
                    perms.push(json!("moderate_members"));
                }
                if !is_banned {
                    let jonas = json!({
                        "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "role_ids": [], "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member"
                    });
                    if let Some(members) = reply.body["members"].as_array_mut() {
                        members.push(jonas);
                    }
                }
                Some(reply)
            }
            _ => workspace(method, path),
        }
    }
}

/// Kai's member row, as the join event and the server's detail carry it.
pub(super) fn kai_member() -> serde_json::Value {
    serde_json::json!({
        "user_id": KAI, "name": "Kai", "username": "kai", "deactivated": false, "bot": false,
        "avatar_url": null,
        "joined_at": "2026-11-17T10:00:00Z", "status_text": null,
        "accent_color": null, "avatar_decoration": null,
        "role": "member", "role_ids": []
    })
}

/// The role writes the fake server saw: method, path and body.
pub(super) type Log = Arc<parking_lot::Mutex<Vec<(String, String, String)>>>;

/// Wohnzimmer with Jonas, answering the role routes and logging them.
pub(super) fn with_roles(
    log: Log,
) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static {
    use crate::app::testkit::{HOME, Reply, roles};
    use serde_json::{Value, json};
    let inner = with_jonas(Arc::default(), Arc::default());
    move |method, path, body| {
        let member_roles = format!("/servers/{HOME}/members/{JONAS}/roles");
        let order = format!("/servers/{HOME}/roles/order");
        if path.starts_with("/roles/") || path == member_roles || path == order {
            log.lock().push((method.into(), path.into(), body.into()));
            let sent: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            return Some(match method {
                // The roles in the order sent, numbered afresh.
                "PUT" if path == order => {
                    let all = roles();
                    let list: Vec<Value> = sent["role_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .filter_map(|(i, id)| {
                            let mut role = all.as_array()?.iter().find(|x| x["id"] == *id)?.clone();
                            role["position"] = json!(i);
                            Some(role)
                        })
                        .collect();
                    Reply::json(Value::Array(list))
                }
                "PUT" => Reply::json(json!({"user_id": JONAS, "role_ids": sent["role_ids"]})),
                // Mitglieder: the holders are the ones added.
                "POST" => {
                    let role = path
                        .trim_start_matches("/roles/")
                        .trim_end_matches("/members");
                    Reply::json(json!({"role_id": role, "user_ids": sent["add"]}))
                }
                "PATCH" => {
                    let id = path.trim_start_matches("/roles/");
                    let mut role = roles()
                        .as_array()
                        .and_then(|r| r.iter().find(|x| x["id"] == id).cloned())
                        .unwrap_or(Value::Null);
                    if let (Some(role), Some(patch)) = (role.as_object_mut(), sent.as_object()) {
                        role.extend(patch.clone());
                    }
                    Reply::json(role)
                }
                _ => Reply::json(Value::Null),
            });
        }
        inner(method, path, body)
    }
}

pub(super) fn logged(log: &Log, method: &str, path: &str) -> Vec<String> {
    log.lock()
        .iter()
        .filter(|(m, p, _)| m == method && p == path)
        .map(|(_, _, b)| b.clone())
        .collect()
}

pub(super) const KAI: &str = "00000000-0000-4000-8000-000000000043";

pub(super) const MIA: &str = "00000000-0000-4000-8000-000000000044";

/// Who holds which role at the stand-in, by user: the roles it answers
/// in the server's members.
pub(super) type Held = Arc<parking_lot::Mutex<HashMap<String, Vec<String>>>>;

/// Wohnzimmer with Jonas, Kai and Mia, whose roles are `held`'s; `POST
/// /roles/{id}/members` changes them and answers the holders, logged.
/// `adjust` changes the server's detail and list entry last.
pub(super) fn with_members(
    log: Log,
    held: Held,
    adjust: impl Fn(&mut serde_json::Value) + Send + Sync + 'static,
) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static {
    use crate::app::testkit::{HOME, Reply};
    use serde_json::{Value, json};
    let inner = with_roles(Log::default());
    move |method, path, body| {
        if method == "POST" && path.starts_with("/roles/") && path.ends_with("/members") {
            log.lock().push((method.into(), path.into(), body.into()));
            let role = path
                .trim_start_matches("/roles/")
                .trim_end_matches("/members");
            let sent: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            let ids = |key: &str| -> Vec<String> {
                sent[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            };
            let mut held = held.lock();
            for user in ids("add") {
                let roles = held.entry(user).or_default();
                if !roles.iter().any(|r| r == role) {
                    roles.push(role.to_owned());
                }
            }
            for user in ids("remove") {
                held.entry(user).or_default().retain(|r| r != role);
            }
            let mut holders: Vec<&String> = held
                .iter()
                .filter(|(_, roles)| roles.iter().any(|r| r == role))
                .map(|(user, _)| user)
                .collect();
            holders.sort();
            return Some(Reply::json(json!({"role_id": role, "user_ids": holders})));
        }
        let mut reply = inner(method, path, body)?;
        if path == "/servers" {
            adjust(&mut reply.body[0]);
        } else if path == format!("/servers/{HOME}") {
            if let Some(members) = reply.body["members"].as_array_mut() {
                let jonas = members[1].clone();
                for (id, name) in [(KAI, "Kai"), (MIA, "Mia")] {
                    let mut m = jonas.clone();
                    m["user_id"] = json!(id);
                    m["name"] = json!(name);
                    members.push(m);
                }
                let held = held.lock();
                for m in members.iter_mut() {
                    let user = m["user_id"].as_str().unwrap_or_default().to_owned();
                    m["role_ids"] = json!(held.get(&user).cloned().unwrap_or_default());
                }
            }
            adjust(&mut reply.body);
        }
        Some(reply)
    }
}
