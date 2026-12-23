//! Follows the accessibility settings of Windows that Gelabber takes over
//! (platform/motion.rs, platform/contrast.rs) on a thread of its own. Windows
//! announces a change to windows only, which winit does not pass on: two
//! cheap calls a second read them instead.

use egui::Context;

use super::{contrast, motion};

const POLL: std::time::Duration = std::time::Duration::from_secs(1);

pub fn watch(ctx: Context) {
    let spawned = std::thread::Builder::new()
        .name("gelabber-settings".into())
        .spawn(move || {
            loop {
                motion::set_system(&ctx, motion::read());
                contrast::set_system(&ctx, contrast::read());
                std::thread::sleep(POLL);
            }
        });
    if let Err(e) = spawned {
        tracing::info!("system settings: {e}");
    }
}
