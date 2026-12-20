//! Copying text (servers/clipboard.ts `copyText`) and pictures
//! (messages/clipboard.ts `copyImage`), which can fail like the browser's:
//! without a display there is no clipboard to write to. And the files a
//! file manager copied, which a paste in the composer attaches (GEL-267).

use std::path::PathBuf;

use egui::Id;
use gelabber_i18n::chat as texts;
use image::RgbaImage;

use crate::platform::files::Notice;
use crate::toasts::Toasts;
use crate::widgets::StatusTone;

/// Writes `text` to the clipboard; false when it could not.
pub type Copier = fn(&egui::Context, &str) -> bool;

fn copier_id() -> Id {
    Id::unique("gelabber-copier")
}

/// egui hands the text to the system clipboard of the window.
fn system(ctx: &egui::Context, text: &str) -> bool {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    ctx.copy_text(text.to_owned());
    true
}

/// `copyText`: whether the text is on the clipboard now.
pub fn copy(ctx: &egui::Context, text: &str) -> bool {
    let copier = ctx
        .data(|d| d.get_temp::<Copier>(copier_id()))
        .unwrap_or(system);
    copier(ctx, text)
}

/// Replaces the system clipboard (tests).
pub fn set_copier(ctx: &egui::Context, copier: Copier) {
    ctx.data_mut(|d| d.insert_temp(copier_id(), copier));
}

/// "Text kopieren" of a message (MessageRow.tsx): a toast either way.
pub fn copy_message(ctx: &egui::Context, text: &str, toasts: &mut Toasts) {
    if copy(ctx, text) {
        toasts.notify(texts::row_copied());
    } else {
        toasts.error(texts::row_copy_failed());
    }
}

/// Puts a picture on the clipboard; false when it could not.
pub type ImageCopier = fn(&egui::Context, RgbaImage) -> bool;

fn image_copier_id() -> Id {
    Id::unique("gelabber-image-copier")
}

/// Not `Context::copy_image`, which only logs when it fails. On X11 the
/// window's own clipboard keeps serving the picture after this one is gone.
fn system_image(_: &egui::Context, image: RgbaImage) -> bool {
    let (width, height) = image.dimensions();
    let data = arboard::ImageData {
        width: width as usize,
        height: height as usize,
        bytes: image.into_raw().into(),
    };
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_image(data))
        .inspect_err(|e| tracing::warn!("copy a picture: {e}"))
        .is_ok()
}

/// Replaces the system clipboard for pictures (tests).
pub fn set_image_copier(ctx: &egui::Context, copier: ImageCopier) {
    ctx.data_mut(|d| d.insert_temp(image_copier_id(), copier));
}

/// The files on the clipboard, as a file manager copies them; none when it
/// holds something else.
pub type FileReader = fn(&egui::Context) -> Vec<PathBuf>;

fn file_reader_id() -> Id {
    Id::unique("gelabber-file-reader")
}

/// arboard reads `text/uri-list` (X11, wlr data-control), `CF_HDROP`
/// (Windows) and the pasteboard's file URLs (macOS). Only read: a cut file
/// stays where it is.
#[cfg(not(test))]
fn system_files(_: &egui::Context) -> Vec<PathBuf> {
    match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get().file_list()) {
        Ok(paths) => paths,
        Err(arboard::Error::ContentNotAvailable) => Vec::new(),
        Err(e) => {
            tracing::debug!("read files from the clipboard: {e}");
            Vec::new()
        }
    }
}

/// Tests never read the machine's clipboard.
#[cfg(test)]
fn system_files(_: &egui::Context) -> Vec<PathBuf> {
    Vec::new()
}

/// The files on the clipboard (GEL-267).
pub fn copied_files(ctx: &egui::Context) -> Vec<PathBuf> {
    let reader = ctx
        .data(|d| d.get_temp::<FileReader>(file_reader_id()))
        .unwrap_or(system_files);
    reader(ctx)
}

/// Replaces the system clipboard for files (tests).
pub fn set_file_reader(ctx: &egui::Context, reader: FileReader) {
    ctx.data_mut(|d| d.insert_temp(file_reader_id(), reader));
}

/// "Bild kopieren" (GEL-132): the original at `url`, fetched with the app's
/// session; a toast either way.
pub fn copy_image(ctx: &egui::Context, client: &gelabber_client::Client, url: &str) {
    let copier = ctx
        .data(|d| d.get_temp::<ImageCopier>(image_copier_id()))
        .unwrap_or(system_image);
    let (ctx, http, url) = (ctx.clone(), client.http().clone(), url.to_owned());
    client.spawn(async move {
        let copied = match http.bytes(&url, gelabber_client::Download::File).await {
            Ok(bytes) => {
                let ctx = ctx.clone();
                // Decoding and the clipboard block.
                tokio::task::spawn_blocking(move || {
                    crate::images::decode_original(&bytes)
                        .is_some_and(|image| copier(&ctx, image.into_rgba8()))
                })
                .await
                .unwrap_or(false)
            }
            Err(e) => {
                tracing::warn!("copy {url}: {e}");
                false
            }
        };
        let notice = if copied {
            Notice::Info(texts::image_copied().to_owned())
        } else {
            Notice::Failed(texts::image_copy_failed().to_owned())
        };
        crate::platform::files::notice(&ctx, notice);
    });
}

/// "Link kopieren" of a message, a channel (GEL-310) or a file (GEL-132): a
/// toast either way.
pub fn copy_place_link(ctx: &egui::Context, link: &str, toasts: &mut Toasts) {
    if copy(ctx, link) {
        toasts.notify(texts::place_link_copied());
    } else {
        toasts.error(texts::place_link_copy_failed());
    }
}

/// "Link kopieren" of the invite dialog (InviteDialog.tsx): its status
/// line, and whether the link went out.
pub fn copy_link(ctx: &egui::Context, link: &str, summary: &str) -> (String, StatusTone, bool) {
    if copy(ctx, link) {
        (texts::link_copied(summary), StatusTone::Success, true)
    } else {
        (texts::link_copy_failed().into(), StatusTone::Error, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_clipboard_is_reported() {
        let ctx = egui::Context::default();
        set_copier(&ctx, |_, _| false);
        let mut toasts = Toasts::default();
        copy_message(&ctx, "Hallo", &mut toasts);
        assert_eq!(toasts.texts(), ["Der Text konnte nicht kopiert werden."]);
        assert_eq!(
            copy_link(&ctx, "https://x/invite/abc", "24 Stunden · Unbegrenzt"),
            (
                "Kopieren fehlgeschlagen. Kopiere den Link manuell.".into(),
                StatusTone::Error,
                false
            )
        );
        set_copier(&ctx, |_, text| text == "Hallo");
        let mut toasts = Toasts::default();
        copy_message(&ctx, "Hallo", &mut toasts);
        assert_eq!(toasts.texts(), ["Text kopiert."]);
    }

    #[test]
    fn a_place_link_that_could_not_be_copied_says_so() {
        let ctx = egui::Context::default();
        set_copier(&ctx, |_, _| false);
        let mut toasts = Toasts::default();
        copy_place_link(&ctx, "https://x/s/a/c/b", &mut toasts);
        assert_eq!(toasts.texts(), ["Der Link konnte nicht kopiert werden."]);
    }
}
