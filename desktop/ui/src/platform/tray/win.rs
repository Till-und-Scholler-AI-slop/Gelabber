//! Windows: the notification area icon through tray-icon (the crate the
//! Tauri app's tray uses). It lives on the UI thread, whose message loop
//! winit runs; clicks arrive through tray-icon's global event handlers.

use std::sync::Arc;

use tray_icon::menu::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::{Entry, Event, Events, Picture, Shown, menu};
use crate::app_icon::AppIcon;

pub struct Win {
    tray: TrayIcon,
    picture: Picture,
    entries: Vec<Entry>,
    // The menu items stay alive with the tray.
    items: Vec<Box<dyn IsMenuItem>>,
}

/// The menu of `entries`; their ids are [`Event::id`], as the menu is
/// built anew.
fn build(entries: &[Entry]) -> Option<(Menu, Vec<Box<dyn IsMenuItem>>)> {
    // A menu takes "&" for the access key; "&&" is one ampersand.
    let text = |label: &str| label.replace('&', "&&");
    let items: Vec<Box<dyn IsMenuItem>> = entries
        .iter()
        .map(|entry| -> Box<dyn IsMenuItem> {
            match entry {
                Entry::Action {
                    label,
                    event,
                    enabled,
                } => Box::new(MenuItem::with_id(event.id(), text(label), *enabled, None)),
                Entry::Heading(label) => Box::new(MenuItem::new(text(label), false, None)),
                Entry::Separator => Box::new(PredefinedMenuItem::separator()),
            }
        })
        .collect();
    let menu = Menu::new();
    for item in &items {
        menu.append(item.as_ref()).ok()?;
    }
    Some((menu, items))
}

impl Win {
    pub fn start(events: Events, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let picture = Picture::app(AppIcon::default(), 32)?;
        let icon = Icon::from_rgba(picture.rgba.clone(), picture.width, picture.height).ok()?;
        let entries = menu(None);
        let (menu, items) = build(&entries)?;
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Gelabber")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build();
        let tray = match tray {
            Ok(tray) => tray,
            Err(e) => {
                tracing::warn!("tray icon: {e}");
                return None;
            }
        };
        let (clicks, click_wake) = (events.clone(), wake.clone());
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                clicks.lock().push(Event::Show);
                click_wake();
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some(picked) = Event::from_id(&event.id.0) {
                events.lock().push(picked);
                wake();
            }
        })));
        Some(Self {
            tray,
            picture,
            entries,
            items,
        })
    }

    pub fn visible(&self) -> bool {
        true
    }

    pub fn show(&mut self, shown: &Shown) {
        let rgba = self.picture.composed(shown);
        if let Ok(icon) = Icon::from_rgba(rgba, self.picture.width, self.picture.height) {
            let _ = self.tray.set_icon(Some(icon));
        }
        let _ = self.tray.set_tooltip(Some(shown.tooltip().join("\n")));
        // Only a new menu replaces the old one, which may be open: muda
        // destroys a dropped menu.
        let entries = menu(shown.call.as_ref());
        if entries != self.entries
            && let Some((menu, items)) = build(&entries)
        {
            self.tray.set_menu(Some(Box::new(menu)));
            self.entries = entries;
            self.items = items;
        }
    }
}
