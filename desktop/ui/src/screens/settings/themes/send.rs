//! "Senden an …" (theme/SendThemeDialog.tsx): a theme as a file, with its
//! name as the text, to a conversation the user writes in.

use egui::Context;
use gelabber_client::{OutgoingFile, SendStatus, Theme as Stored};
use gelabber_i18n::{chat, themes as texts};
use uuid::Uuid;

use super::{sync, theme_file};
use crate::app::AppCtx;
use crate::screens::chat::{forward, row};
use crate::screens::shell::overlays::picker::{self, PickerState, Row};
use crate::screens::shell::overlays::switcher;
use crate::theme::Theme;
use crate::widgets::Modal;

pub(super) struct SendDialog {
    theme: Stored,
    picker: PickerState,
    /// Server details were asked for once.
    loading: bool,
}

/// A theme on its way: its row is in the conversation, which is not open.
pub(super) struct Sent {
    channel: Uuid,
    nonce: Uuid,
    name: String,
    /// Its row was there: once it is gone, the message is.
    seen: bool,
}

impl SendDialog {
    pub(super) fn new(theme: Stored) -> Self {
        Self {
            theme,
            picker: PickerState::default(),
            loading: false,
        }
    }

    /// False once it is closed.
    pub(super) fn show(&mut self, ctx: &Context, app: &mut AppCtx) -> bool {
        let now = app.client.http().server_now();
        let (conversations, missing) = app
            .client
            .with_state(|s| forward::conversations(s, true, false, now));
        if !self.loading {
            self.loading = true;
            for server in missing {
                app.client.refresh_server(server);
            }
        }
        let look = Theme::of(ctx);
        let (ids, rows): (Vec<Uuid>, Vec<Row>) = switcher::rank(conversations, &self.picker.query)
            .iter()
            .filter_map(|entry| {
                let channel = entry.target.conversation()?;
                Some((channel, switcher::row_of(entry, &look)))
            })
            .unzip();
        let query = self.picker.query.trim();
        let empty = if query.is_empty() {
            chat::forward_none().to_owned()
        } else {
            chat::forward_empty(query)
        };
        let mut picked = None;
        let output = Modal::new("send-theme", texts::send_title()).search().show(
            ctx,
            |ui| {
                picked = picker::show(
                    ui,
                    app.images,
                    "send-theme",
                    &mut self.picker,
                    chat::forward_search(),
                    chat::forward_search_placeholder(),
                    &rows,
                    &empty,
                    false,
                );
            },
            None,
        );
        if let Some(i) = picked {
            self.send(ctx, app, ids[i], &rows[i].label);
            return false;
        }
        !output.close_requested
    }

    fn send(&self, ctx: &Context, app: &mut AppCtx, channel: Uuid, name: &str) {
        let (filename, data) = theme_file(&self.theme);
        let file = OutgoingFile {
            filename,
            content_type: "application/json".into(),
            data: data.into(),
            ..OutgoingFile::default()
        };
        // A name with "@everyone" in it calls nobody.
        let text = self.theme.name.replace('@', "@\u{200b}");
        let Some(nonce) = app.client.send_files(channel, &text, vec![file], None) else {
            return;
        };
        sync(ctx).lock().sent.push(Sent {
            channel,
            nonce,
            name: name.to_owned(),
            seen: false,
        });
        app.toasts.notify(texts::send_started(name));
    }
}

/// Says which theme did not go out, wherever the user is by then; its row
/// in the conversation offers to send it again.
pub(super) fn settle(ctx: &Context, app: &mut AppCtx) {
    let shared = sync(ctx);
    let mut s = shared.lock();
    if s.sent.is_empty() {
        return;
    }
    s.sent.retain_mut(|sent| {
        let row = app.client.with_state(|state| {
            let history = state.messages(sent.channel)?;
            let row = history.pending.iter().find(|p| p.nonce == sent.nonce)?;
            Some(row.clone())
        });
        let Some(row) = row else { return !sent.seen };
        sent.seen = true;
        let failed = matches!(row.status, SendStatus::Failed(_));
        if failed {
            let why = row::failure_line(&row).text;
            app.toasts.error(texts::send_failed(&sent.name, &why));
        }
        !failed
    });
}
