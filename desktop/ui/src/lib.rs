//! Gelabber's native desktop interface in egui. It mirrors the web client
//! (web/src) screen by screen; `desktop/parity` compares both.

pub mod app;
pub mod app_icon;
mod bot_label;
pub mod drops;
pub mod fonts;
pub mod gradient;
pub mod icons;
mod icons_generated;
pub mod images;
pub mod initials;
pub mod links;
pub mod name;
pub mod notices;
pub mod platform;
pub mod route;
pub mod rules;
pub mod screens;
pub mod selection;
pub mod server_tag;
pub mod setup;
pub mod shortcuts;
pub mod style;
pub mod task;
pub mod text;
pub mod theme;
pub mod timeout;
pub mod toasts;
pub mod username;
pub mod whats_new;
pub mod widgets;

pub use app::{AppCtx, GelabberApp, Location, Nav};
pub use setup::Launcher;
pub use theme::Theme;
