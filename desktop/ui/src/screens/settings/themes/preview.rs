//! A theme tried on (GEL-224, theme/preview.ts and ThemePreviewBar.tsx):
//! shown across the whole app while the user looks around in it, but never
//! written to the account, this device or the next start until they keep it.

use egui::{Context, Key, Modifiers, Rangef};
use gelabber_client::Theme as Stored;
use gelabber_i18n::{common, themes as texts};

use super::{MAX_THEMES, choose_theme, custom_id, save_theme, sync, sync_state, theme_name};
use crate::app::AppCtx;
use crate::platform::update::{self, NoticeButton};
use crate::screens::settings::{close, page_state};
use crate::screens::shell::top_notices;

/// Below the shell's 52px header, as the other top notices.
const TOP: f32 = 52.0 + 8.0;
/// Under another top notice.
const GAP: f32 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Preview {
    /// From the gallery: a theme's id, "system" or "desktop".
    Listed(String),
    /// From a file in a chat.
    File(Box<Stored>),
    /// The editor's draft as it is now.
    Draft(Box<Stored>),
}

pub(super) fn current(ctx: &Context) -> Option<Preview> {
    sync(ctx).lock().preview.clone()
}

pub(super) fn show(ctx: &Context, preview: Preview) {
    sync(ctx).lock().preview = Some(preview);
    ctx.request_repaint();
}

pub(super) fn end(ctx: &Context) {
    sync(ctx).lock().preview = None;
    ctx.request_repaint();
}

/// Whether the app shows the editor's draft.
pub(crate) fn shows_draft(ctx: &Context) -> bool {
    matches!(sync(ctx).lock().preview, Some(Preview::Draft(_)))
}

/// Ends the look at the app in a draft that is gone.
pub(super) fn end_draft(ctx: &Context) {
    if shows_draft(ctx) {
        end(ctx);
    }
}

/// Esc ends the preview, ahead of what else it does on the page (mark a
/// channel as read, close the settings). True where it took the key.
pub(crate) fn escape(ctx: &Context) -> bool {
    let ends = sync(ctx).lock().preview.is_some()
        // `consume_key` would take Shift+Esc too.
        && ctx.input_mut(|i| {
            i.modifiers.is_none() && i.consume_key(Modifiers::NONE, Key::Escape)
        });
    if ends {
        end(ctx);
    }
    ends
}

/// "Anprobieren" on a theme file in a chat.
pub(crate) fn try_on_file(ctx: &Context, theme: Stored) {
    show(ctx, Preview::File(Box::new(theme)));
}

/// "Behalten" on a theme file: saves a copy and applies it. Always a new
/// theme: one kept from the same file before may have been edited since.
pub(crate) fn keep_file(ctx: &Context, app: &mut AppCtx, mut theme: Stored) {
    if sync_state(ctx, app).doc.custom_themes.len() >= MAX_THEMES {
        app.toasts.error(texts::error_too_many());
        return;
    }
    theme.id = custom_id();
    let message = texts::notice_applied(&theme.name);
    let kept = save_theme(ctx, app, theme);
    after_keep(ctx, app, kept, message);
}

fn keep(ctx: &Context, app: &mut AppCtx, preview: Preview) {
    match preview {
        Preview::File(theme) => keep_file(ctx, app, *theme),
        Preview::Listed(id) => {
            let doc = sync_state(ctx, app).doc;
            let kept = choose_theme(ctx, app, &doc, &id);
            after_keep(
                ctx,
                app,
                kept,
                texts::notice_applied(&theme_name(&doc, &id)),
            );
        }
        Preview::Draft(theme) => {
            let kept = save_theme(ctx, app, *theme);
            if kept {
                page_state(ctx).lock().themes.drop_draft();
            }
            after_keep(ctx, app, kept, texts::notice_saved().into());
        }
    }
}

fn after_keep(ctx: &Context, app: &mut AppCtx, kept: bool, message: String) {
    if kept {
        end(ctx);
        app.toasts.notify(message);
    } else {
        let why = sync_state(ctx, app).error;
        app.toasts
            .error(why.as_deref().unwrap_or(common::not_saved()));
    }
}

/// "„Nord“ wird angezeigt · Behalten · Zurück", under the top bar on every
/// page while a theme is tried on.
pub(crate) fn bar(ctx: &Context, app: &mut AppCtx) {
    // Where no page took the key.
    if close::esc_is_free(ctx) && escape(ctx) {
        return;
    }
    let Some(preview) = current(ctx) else { return };
    let doc = sync_state(ctx, app).doc;
    let name = match &preview {
        Preview::Listed(id) => theme_name(&doc, id),
        Preview::File(theme) | Preview::Draft(theme) => theme.name.trim().to_owned(),
    };
    let button = |label, primary| NoticeButton {
        label,
        primary,
        external: false,
    };
    let back = button(common::back(), false);
    // A theme needs a name to be kept.
    let (name, buttons) = if name.is_empty() {
        (texts::workbench_new_theme().to_owned(), vec![back])
    } else {
        (name, vec![button(texts::action_keep(), true), back])
    };
    let middle = ctx.content_rect().center().x;
    let middle = Rangef::new(middle, middle);
    let top = top_notices::bottom_over_others(ctx, middle, top_notices::THEME_BAR)
        .map_or(TOP, |bottom| (bottom + GAP).max(TOP));
    let text = texts::preview_bar_showing(&name);
    let clicked = update::paint_notice(
        ctx,
        top_notices::THEME_BAR,
        top,
        &text,
        None,
        &buttons,
        true,
    );
    match clicked {
        Some(i) if i + 1 == buttons.len() => end(ctx),
        Some(_) => keep(ctx, app, preview),
        None => {}
    }
}
