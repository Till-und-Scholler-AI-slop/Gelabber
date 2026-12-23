use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;

const PATH: &str = "/api/me/display-settings";
const DS: GatewayEvent = GatewayEvent::Frame(ServerFrame::DisplaySettings);

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client
}

fn shown(client: &Client) -> Option<DisplaySettings> {
    client.with_state(|s| s.display_settings)
}

fn settled(client: &Client) -> bool {
    client.with_state(|s| {
        matches!(
            s.op("set_display_settings"),
            Some(OpState::Done | OpState::Failed(_))
        )
    })
}

fn no_reactions() -> DisplaySettings {
    DisplaySettings {
        reactions: false,
        ..DisplaySettings::default()
    }
}

/// `ds` says that another device changed them.
#[test]
fn a_change_on_another_device_is_read() {
    let (url, seen) = routes(|_| {
        let body = serde_json::to_string(&no_reactions()).unwrap();
        ("200 OK", body)
    });
    let client = client(&url);
    client.on_gateway(DS);
    wait("the settings", || shown(&client).is_some());
    assert_eq!(shown(&client), Some(no_reactions()));
    assert_eq!(*seen.lock(), [format!("GET {PATH} HTTP/1.1")]);
}

#[test]
fn a_change_shows_at_once_and_the_answer_counts() {
    // The answer also has what another device turned off meanwhile.
    let (url, _) = routes(|_| {
        let body = serde_json::json!({
            "autoplay_gifs": true, "link_previews": false, "reactions": false,
        });
        ("200 OK", body.to_string())
    });
    let client = client(&url);
    client.set_display_settings(DisplayChange {
        reactions: Some(false),
        ..DisplayChange::default()
    });
    assert!(!shown(&client).unwrap().reactions);
    wait("the answer", || settled(&client));
    let expected = DisplaySettings {
        link_previews: false,
        ..no_reactions()
    };
    assert_eq!(shown(&client), Some(expected));
}

/// The server tells every socket of the account before it answers, the
/// changing one's too.
#[test]
fn a_change_settles_although_its_own_notice_comes_first() {
    let (url, _) = routes(|line| {
        if line.starts_with("PUT") {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let body = serde_json::to_string(&no_reactions()).unwrap();
        ("200 OK", body)
    });
    let client = client(&url);
    client.set_display_settings(DisplayChange {
        reactions: Some(false),
        ..DisplayChange::default()
    });
    client.on_gateway(DS);
    wait("the answer", || settled(&client));
    assert_eq!(shown(&client), Some(no_reactions()));
}

#[test]
fn a_change_that_fails_goes_back_to_what_the_server_has() {
    let (url, seen) = routes(|line| {
        if line.starts_with("PUT") {
            let body = r#"{"error":{"code":"internal","message":"x"}}"#;
            return ("500 Internal Server Error", body.into());
        }
        let body = serde_json::to_string(&no_reactions()).unwrap();
        ("200 OK", body)
    });
    let client = client(&url);
    client.set_display_settings(DisplayChange {
        autoplay_gifs: Some(false),
        ..DisplayChange::default()
    });
    wait("the server's settings", || {
        shown(&client) == Some(no_reactions())
    });
    assert!(
        client.with_state(|s| { matches!(s.op("set_display_settings"), Some(OpState::Failed(_))) })
    );
    assert_eq!(seen.lock().len(), 2);
}

/// Remove in v0.33.
#[test]
fn a_v0_31_server_has_no_switches() {
    let (url, seen) = routes(|_| {
        let body = r#"{"error":{"code":"not_found","message":"x"}}"#;
        ("404 Not Found", body.into())
    });
    let client = client(&url);
    client.write(|s| s.display_settings = Some(no_reactions()));
    client.on_gateway(DS);
    wait("the answer", || {
        !seen.lock().is_empty() && shown(&client).is_none()
    });
}
