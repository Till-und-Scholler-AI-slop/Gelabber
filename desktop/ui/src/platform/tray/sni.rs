//! Linux: a StatusNotifierItem through ksni (KDE, GNOME with the
//! AppIndicator extension, waybar, swaybar). A left click shows the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;

use super::{Entry, Event, Events, Picture, Shown, menu};
use crate::app_icon::AppIcon;

struct Item {
    events: Events,
    wake: Arc<dyn Fn() + Send + Sync>,
    online: Arc<AtomicBool>,
    look: Look,
}

/// What [`Shown`] looks like here, made on the window's thread.
struct Look {
    /// ARGB32 in network byte order, as the specification has it.
    icon: Vec<ksni::Icon>,
    title: String,
    description: String,
    menu: Vec<Entry>,
}

impl Look {
    fn of(picture: Option<&mut Picture>, shown: &Shown) -> Self {
        let icon = picture.map(|picture| ksni::Icon {
            width: picture.width as i32,
            height: picture.height as i32,
            data: picture
                .composed(shown)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect(),
        });
        let mut lines = shown.tooltip().into_iter();
        Self {
            icon: icon.into_iter().collect(),
            title: lines.next().unwrap_or_default(),
            description: lines.collect::<Vec<_>>().join("\n"),
            menu: menu(shown.call.as_ref()),
        }
    }
}

impl Item {
    fn send(&self, event: Event) {
        self.events.lock().push(event);
        (self.wake)();
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        crate::platform::app_id().into()
    }

    fn title(&self) -> String {
        "Gelabber".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Communications
    }

    // No `icon_name`: hosts prefer a theme icon over the pixmap, so an
    // installed `gelabber` icon would hide the unread dot.
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.look.icon.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.look.title.clone(),
            description: self.look.description.clone(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Event::Show);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        // dbusmenu takes "_" for the access key; "__" is one underscore.
        let text = |label: &str| label.replace('_', "__");
        self.look
            .menu
            .iter()
            .map(|entry| match entry {
                Entry::Action {
                    label,
                    event,
                    enabled,
                } => {
                    let event = *event;
                    StandardItem {
                        label: text(label),
                        enabled: *enabled,
                        activate: Box::new(move |item: &mut Self| item.send(event)),
                        ..Default::default()
                    }
                    .into()
                }
                Entry::Heading(label) => StandardItem {
                    label: text(label),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                Entry::Separator => ksni::MenuItem::Separator,
            })
            .collect()
    }

    fn watcher_online(&self) {
        self.online.store(true, Ordering::Relaxed);
    }

    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.online.store(false, Ordering::Relaxed);
        // Keep the item: a host that comes back shows it again.
        true
    }
}

pub struct Sni {
    handle: Handle<Item>,
    online: Arc<AtomicBool>,
    picture: Option<Picture>,
}

impl Sni {
    pub fn start(events: Events, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let online = Arc::new(AtomicBool::new(true));
        let mut picture = Picture::app(AppIcon::default(), 64);
        let item = Item {
            events,
            wake,
            online: online.clone(),
            look: Look::of(picture.as_mut(), &Shown::default()),
        };
        // A sandbox may own no well-known name: the item goes by its
        // connection's unique name there (the Flatpak, GEL-249).
        match item.disable_dbus_name(crate::platform::flatpak()).spawn() {
            Ok(handle) => Some(Self {
                handle,
                online,
                picture,
            }),
            Err(e) => {
                tracing::info!("no tray: {e}");
                None
            }
        }
    }

    pub fn visible(&self) -> bool {
        self.online.load(Ordering::Relaxed) && !self.handle.is_closed()
    }

    /// The host asks for icon, tooltip and menu again after an update.
    pub fn show(&mut self, shown: &Shown) {
        let look = Look::of(self.picture.as_mut(), shown);
        self.handle.update(|item| item.look = look);
    }
}

impl Drop for Sni {
    fn drop(&mut self) {
        let _ = self.handle.shutdown();
    }
}
