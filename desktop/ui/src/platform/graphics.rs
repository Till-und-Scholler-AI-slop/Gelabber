//! The graphics memory of the window: how the driver lends it, and how
//! dropped pictures leave it without a frame.

use std::sync::Arc;

use eframe::egui_wgpu::{RenderState, WgpuSetupCreateNew};
use eframe::wgpu;

/// wgpu takes graphics memory in blocks and gives a block back once nothing
/// is left in it. Its own 128 to 256 MB never empty: a few icons keep each,
/// and the memory of hundreds of dropped pictures with it. Smaller than this
/// (8 and 16 MB were measured), every video frame's upload gets a block of
/// its own and takes four times as long.
const BLOCK: u64 = 32 * 1024 * 1024;

/// Takes the graphics memory in blocks small enough to be given back.
/// Vulkan and Direct3D 12; Metal has no blocks.
pub fn lend_small_blocks(setup: &mut WgpuSetupCreateNew) {
    let device = Arc::clone(&setup.device_descriptor);
    setup.device_descriptor = Arc::new(move |adapter| wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::Manual {
            suballocated_device_memory_block_size: BLOCK..BLOCK,
        },
        ..device(adapter)
    });
}

/// Frees textures egui let go of now rather than with its next frame: a
/// window nobody sees draws none, and not every system says that it is
/// hidden (Wayland). egui's own, later free finds nothing and does nothing.
pub fn free(renderer: &RenderState, textures: &[egui::TextureId]) {
    if textures.is_empty() {
        return;
    }
    let mut renderer = renderer.renderer.write();
    for id in textures {
        renderer.free_texture(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::PHOTO;
    use eframe::egui_wgpu::{RendererOptions, WgpuSetup};

    const MB: u64 = 1024 * 1024;

    /// GEL-1100: a page's icons, 60 photos and a later page's icon, then
    /// only the icons. The memory goes back to the system, not only to wgpu.
    #[test]
    fn the_memory_of_freed_pictures_goes_back_to_the_system() {
        let mut setup = egui_kittest::wgpu::default_wgpu_setup();
        if let WgpuSetup::CreateNew(setup) = &mut setup {
            lend_small_blocks(setup);
        }
        let render = egui_kittest::wgpu::create_render_state(setup, RendererOptions::PREDICTABLE);
        let load = |id: u64, size: [usize; 2]| {
            let id = egui::TextureId::Managed(id);
            let image = egui::ColorImage::filled(size, egui::Color32::GOLD);
            render.renderer.write().update_texture(
                &render.device,
                &render.queue,
                id,
                &egui::epaint::ImageDelta::full(image, PHOTO),
            );
            render.queue.submit([]);
            id
        };
        let reserved = || {
            render
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the device works");
            let report = render.device.generate_allocator_report();
            report.map(|report| report.total_reserved_bytes)
        };
        // Metal has no blocks to report.
        if cfg!(target_os = "macos") && reserved().is_none() {
            return;
        }
        for icon in 0..20 {
            load(icon, [64, 64]);
        }
        let photos: Vec<_> = (100..160).map(|id| load(id, [1024, 683])).collect();
        load(200, [64, 64]);
        let full = reserved().unwrap();
        free(&render, &photos);
        render.queue.submit([]);
        let left = reserved().unwrap();
        assert!(full > 160 * MB, "{} MB", full / MB);
        assert!(left < 100 * MB, "{} of {} MB", left / MB, full / MB);
    }

    /// GEL-1056 on a real window: minimised it still gets passes that say so,
    /// an unseen picture leaves the graphics memory there, and the window
    /// comes back with the picture it showed. Windows only: its CI runner has
    /// a desktop, and nobody's screen is in the way.
    #[cfg(windows)]
    #[test]
    fn a_window_minimised_for_long_comes_back_with_its_picture() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        use winit::platform::windows::EventLoopBuilderExtWindows;

        use crate::images::{Fit, Images};

        #[derive(Clone, Copy)]
        enum Step {
            Shown,
            Minimising,
            Returning { drawn: u32 },
        }

        struct Window {
            images: Images,
            step: Step,
            drawn: u32,
            old: Option<egui::TextureId>,
            started: Instant,
            done: Arc<AtomicBool>,
        }

        impl eframe::App for Window {
            fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
                assert!(self.started.elapsed() < Duration::from_secs(60));
                ctx.request_repaint_after(Duration::from_millis(20));
                let render = frame.wgpu_render_state().expect("wgpu");
                let there = |id| render.renderer.read().texture(&id).is_some();
                let shown = || self.images.peek("/shown.png", Fit::Full).map(|t| t.id());
                let minimised = ctx.input(|i| i.viewport().minimized) == Some(true);
                match self.step {
                    Step::Shown if self.drawn > 5 => {
                        self.old = self.images.peek("/old.png", Fit::Full).map(|t| t.id());
                        assert!(there(self.old.unwrap()));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        self.step = Step::Minimising;
                    }
                    Step::Minimising if minimised => {
                        let later = Instant::now() + Duration::from_secs(6 * 60);
                        let dropped = self.images.drop_unseen(ctx, true, later);
                        free(render, &dropped);
                        assert!(!there(self.old.unwrap()));
                        assert!(shown().is_some_and(there));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        self.step = Step::Returning { drawn: self.drawn };
                    }
                    Step::Returning { drawn } if !minimised && self.drawn > drawn + 5 => {
                        assert!(shown().is_some_and(there));
                        self.done.store(true, Ordering::SeqCst);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    _ => {}
                }
            }

            fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
                if self.drawn == 0 {
                    self.images.put(ui.ctx(), "/old.png", [400, 300]);
                    self.images.put(ui.ctx(), "/shown.png", [400, 300]);
                }
                self.drawn += 1;
                let state = self.images.get(ui.ctx(), "/shown.png");
                ui.image(state.texture().expect("it stays"));
            }
        }

        let done = Arc::new(AtomicBool::new(false));
        let mut options = eframe::NativeOptions {
            renderer: eframe::Renderer::Wgpu,
            // A test does not run on the main thread.
            event_loop_builder: Some(Box::new(|builder| {
                builder.with_any_thread(true);
            })),
            ..Default::default()
        };
        if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
            lend_small_blocks(setup);
        }
        let window = Window {
            images: Images::new(gelabber_client::Client::new("http://127.0.0.1:9").unwrap()),
            step: Step::Shown,
            drawn: 0,
            old: None,
            started: Instant::now(),
            done: Arc::clone(&done),
        };
        eframe::run_native("Gelabber", options, Box::new(|_| Ok(Box::new(window)))).unwrap();
        assert!(done.load(Ordering::SeqCst), "the window closed early");
    }
}
