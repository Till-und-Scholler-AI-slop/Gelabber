//! The tray in a desktop session: a private session bus with a
//! StatusNotifierWatcher as KDE, waybar or the GNOME extension run one. The
//! item registers, shows its title, tooltip and icon, follows the unread
//! state and the call, and its click and menu reach the app. Without a watcher there is
//! no tray (and so no close-to-tray). Its own binary: it points the session
//! bus of the whole process at the private one. Without dbus-daemon it is
//! skipped, and fails in CI (`gelabber_testing::missing`).
#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use gelabber_ui::platform::call_control::{CallAction, Control, InCall, Lock};
use gelabber_ui::platform::tray::{Event, Events, Tray, Unread};
use zbus::blocking::{Connection, Proxy, connection};
use zbus::zvariant::OwnedValue;

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn private_bus() -> Option<(Daemon, String)> {
    const CONFIG: &str = r#"<busconfig>
      <type>session</type>
      <listen>unix:tmpdir=/tmp</listen>
      <auth>EXTERNAL</auth>
      <policy context="default">
        <allow send_destination="*" eavesdrop="true"/>
        <allow eavesdrop="true"/>
        <allow own="*"/>
      </policy>
    </busconfig>"#;
    let config =
        std::env::temp_dir().join(format!("gelabber-tray-bus-{}.conf", std::process::id()));
    std::fs::write(&config, CONFIG).expect("the bus configuration");
    let spawned = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => panic!("dbus-daemon: {error}"),
    };
    let output = child.stdout.take().expect("piped");
    let daemon = Daemon(child);
    let mut address = String::new();
    BufReader::new(output)
        .read_line(&mut address)
        .expect("the bus address");
    assert!(
        !address.trim().is_empty(),
        "dbus-daemon printed no address (it exited, or rejected {})",
        config.display()
    );
    let _ = std::fs::remove_file(config);
    Some((daemon, address.trim().to_owned()))
}

struct Watcher {
    items: Mutex<mpsc::Sender<String>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        let _ = self.items.lock().unwrap().send(service);
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        Vec::new()
    }
}

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;
type ToolTip = (String, Pixmaps, String, String);
type Props = HashMap<String, OwnedValue>;
/// A dbusmenu entry: id, properties, children.
type Layout = (i32, Props, Vec<OwnedValue>);

/// The menu as a host shows it: id, label ("-" for a separator), enabled.
fn entries(menu: &Proxy) -> Vec<(i32, String, bool)> {
    let (_revision, (_, _, children)): (u32, Layout) = menu
        .call("GetLayout", &(0i32, -1i32, Vec::<&str>::new()))
        .unwrap();
    children
        .into_iter()
        .map(|child| {
            let (id, props, _) = Layout::try_from(child).unwrap();
            let text = |key: &str| props.get(key).map(|v| String::try_from(v.clone()).unwrap());
            let enabled = props
                .get("enabled")
                .is_none_or(|v| bool::try_from(v.clone()).unwrap());
            let label = match text("type").as_deref() {
                Some("separator") => "-".to_owned(),
                _ => text("label").unwrap_or_default(),
            };
            (id, label, enabled)
        })
        .collect()
}

fn labels(entries: &[(i32, String, bool)]) -> Vec<(&str, bool)> {
    entries
        .iter()
        .map(|(_, label, enabled)| (label.as_str(), *enabled))
        .collect()
}

/// Polls until `done`; a wait that never ends is nextest's to stop, and
/// `what` says in its output what the test waited for (GEL-495).
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    eprintln!("waiting for {what}");
    while !done() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_tray_registers_follows_the_unread_state_and_answers_clicks() {
    let Some((_daemon, address)) = private_bus() else {
        return gelabber_testing::missing("dbus-daemon");
    };
    // SAFETY: the only test of this binary, before any thread reads it.
    unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address) };
    let events = Events::default();
    let woken = Arc::new(Mutex::new(0u32));
    let wake = {
        let woken = woken.clone();
        Arc::new(move || *woken.lock().unwrap() += 1)
    };

    // No host on the bus: no tray, so the app offers no close-to-tray.
    assert!(Tray::start(events.clone(), wake.clone()).is_none());

    let (items, registered) = mpsc::channel();
    let _watcher = connection::Builder::address(address.as_str())
        .unwrap()
        .name("org.kde.StatusNotifierWatcher")
        .unwrap()
        .serve_at(
            "/StatusNotifierWatcher",
            Watcher {
                items: Mutex::new(items),
            },
        )
        .unwrap()
        .build()
        .unwrap();
    let mut tray = Tray::start(events.clone(), wake).expect("a tray with a host");
    let service = registered.recv().unwrap();
    assert!(tray.visible());

    let bus = Connection::session().unwrap();
    // Read afresh each time, as a host does on NewToolTip and NewIcon.
    let item: Proxy = zbus::blocking::proxy::Builder::new(&bus)
        .destination(service.as_str())
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface("org.kde.StatusNotifierItem")
        .unwrap()
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .unwrap();
    let text = |name: &str| item.get_property::<String>(name).unwrap();
    assert_eq!(text("Id"), gelabber_ui::platform::app_id());
    assert_eq!(text("Title"), "Gelabber");
    assert_eq!(text("Category"), "Communications");
    // (icon name, icon pixmap, title, description)
    let tip = || item.get_property::<ToolTip>("ToolTip").unwrap().2;
    assert_eq!(tip(), "Gelabber");
    let icon = || item.get_property::<Pixmaps>("IconPixmap").unwrap();
    let quiet = icon();
    assert_eq!(quiet.len(), 1);
    let (width, height, data) = &quiet[0];
    assert_eq!(data.len(), (width * height * 4) as usize);

    // Three new messages: the tooltip says so and the icon gets its dot.
    tray.set_unread(Unread {
        count: 3,
        any: true,
    });
    wait_until("the tooltip follows", || {
        tip() == "Gelabber: 3 neue Nachrichten"
    });
    assert_ne!(icon(), quiet, "the unread dot");

    // A click on the icon shows the window; the menu's entries do their part.
    item.call_method("Activate", &(0i32, 0i32)).unwrap();
    wait_until("the click", || !events.lock().is_empty());
    assert_eq!(std::mem::take(&mut *events.lock()), vec![Event::Show]);

    let menu = Proxy::new(&bus, service.as_str(), "/MenuBar", "com.canonical.dbusmenu").unwrap();
    // Outside a call: open and quit only.
    assert_eq!(
        labels(&entries(&menu)),
        [("Gelabber öffnen", true), ("Beenden", true)]
    );
    let click = |label: &str| {
        let (id, ..) = entries(&menu)
            .into_iter()
            .find(|(_, l, _)| l == label)
            .unwrap_or_else(|| panic!("no entry {label}"));
        menu.call_method(
            "Event",
            &(id, "clicked", zbus::zvariant::Value::I32(0), 0u32),
        )
        .unwrap();
    };
    click("Beenden");
    wait_until("Beenden", || !events.lock().is_empty());
    assert_eq!(std::mem::take(&mut *events.lock()), vec![Event::Quit]);
    click("Gelabber öffnen");
    wait_until("Gelabber öffnen", || !events.lock().is_empty());
    assert_eq!(std::mem::take(&mut *events.lock()), vec![Event::Show]);
    assert!(*woken.lock().unwrap() >= 3, "each click wakes the window");

    // In a call (GEL-245): the tooltip names the channel first, the icon
    // takes the call's mark, the menu its controls. "_" stays a character.
    let description = || item.get_property::<ToolTip>("ToolTip").unwrap().3;
    let unread = icon();
    let call = |mic| InCall {
        channel: "Plauder_ecke".into(),
        mic,
        headset: Control::On,
    };
    tray.set_call(Some(call(Control::On)));
    wait_until("the call's tooltip", || tip() == "Plauder_ecke · Im Anruf");
    assert_eq!(description(), "Gelabber: 3 neue Nachrichten");
    let in_call = icon();
    assert_ne!(in_call, unread, "the call's mark");
    assert_eq!(
        labels(&entries(&menu)),
        [
            ("Gelabber öffnen", true),
            ("-", true),
            ("Plauder__ecke", false),
            ("Stummschalten", true),
            ("Taubschalten", true),
            ("Anruf verlassen", true),
            ("-", true),
            ("Beenden", true),
        ]
    );
    click("Stummschalten");
    wait_until("Stummschalten", || !events.lock().is_empty());
    assert_eq!(
        std::mem::take(&mut *events.lock()),
        vec![Event::Call(CallAction::Mute)]
    );
    click("Anruf verlassen");
    wait_until("Anruf verlassen", || !events.lock().is_empty());
    assert_eq!(
        std::mem::take(&mut *events.lock()),
        vec![Event::Call(CallAction::Leave)]
    );

    // A moderator muted the account: the entry says so and does nothing.
    tray.set_call(Some(call(Control::Locked(Lock::Moderator))));
    wait_until("the muted tooltip", || tip() == "Plauder_ecke · Stumm");
    assert_ne!(icon(), in_call, "the crossed mark");
    assert_eq!(
        labels(&entries(&menu))[3],
        ("Von einem Moderator stummgeschaltet", false)
    );

    // The call ended: the menu is as before it.
    tray.set_call(None);
    wait_until("the tooltip without the call", || {
        tip() == "Gelabber: 3 neue Nachrichten"
    });
    assert_eq!(description(), "");
    assert_eq!(icon(), unread);
    assert_eq!(
        labels(&entries(&menu)),
        [("Gelabber öffnen", true), ("Beenden", true)]
    );
}
