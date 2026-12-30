//! Voice: a voice channel's page with its room and stage, the call bar,
//! and the pieces the shell's sidebar, member panel and overview take from
//! the call (web voice/, components/Voice*.tsx). Everything reads
//! `gelabber_call::CallState` and the gateway's roster each frame and
//! sends the call's commands.

mod bar_layout;
mod bubble;
pub mod call_bar;
pub mod camera_preview;
pub mod chat;
pub mod chips;
mod connection;
pub mod conversation;
pub mod diagnostics;
pub mod dialogs;
pub(crate) mod entry;
pub mod floating;
pub(crate) mod fullscreen;
pub mod hint;
pub mod join_bar;
pub mod levels;
mod live_menu;
pub mod live_preview;
pub mod live_sound;
pub mod look;
pub(crate) mod menu;
pub mod mixer;
pub mod page;
pub mod picture_hint;
pub mod picture_stats;
pub mod place;
pub mod quick;
pub mod ring;
pub mod ring_card;
pub mod room_view;
mod scene;
pub mod session;
pub mod sound_app;
pub mod stage;
pub mod summary;
pub mod sync;
pub mod tile;
pub mod video;
pub mod volume;
pub mod watchers;
pub mod window;
pub mod zoom;

pub use page::show;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_chat;
#[cfg(test)]
mod tests_conversation;
