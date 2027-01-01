//! The question before unsaved texts are left (GEL-134): it names their
//! pages and can save them on the way out.

use gelabber_i18n::{common, server_settings as texts};

use super::{State, View};
use crate::app::{AppCtx, Then};
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Modal};

/// Asks once the user wants to go elsewhere with something unsaved, and goes
/// there when it is saved or given up.
pub(super) fn question(ctx: &egui::Context, app: &mut AppCtx, st: &mut State, view: &View<'_>) {
    if !app.nav.leaving() {
        st.saving_to_leave.clear();
        return;
    }
    if !app.nav.unsaved() {
        leave(ctx, app);
        return;
    }
    let unsaved = st.unsaved_pages(view.detail);
    if !st.saving_to_leave.is_empty() {
        // On its way: refused, it stays on the page that says why.
        if !unsaved.iter().any(|page| st.saving(*page)) {
            st.saving_to_leave.clear();
            app.nav.stay();
            st.go = unsaved.first().copied();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let names: Vec<&str> = unsaved.iter().map(|page| page.label()).collect();
    let mut picked = None;
    let mut footer = |ui: &mut egui::Ui| {
        for (button, choice) in [
            (Button::new(common::save()).primary(), Choice::Save),
            (Button::new(common::discard()), Choice::Discard),
            (Button::new(texts::leave_stay()).ghost(), Choice::Stay),
        ] {
            if ui.add(button).clicked() {
                picked = Some(choice);
            }
        }
    };
    let message = texts::leave_message(&names);
    let output = Modal::new("server-settings-leave", texts::leave_title()).show(
        ctx,
        |ui| {
            let c = Theme::of(ui.ctx()).c;
            let shown = text::label(ui, &message, text::BODY, c.text);
            crate::widgets::announce(&shown, egui::Role::Label, &message);
        },
        Some(&mut footer),
    );
    if output.close_requested {
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        picked = Some(Choice::Stay);
    }
    match picked {
        Some(Choice::Stay) => app.nav.stay(),
        Some(Choice::Discard) => leave(ctx, app),
        Some(Choice::Save) => {
            let sent: Vec<bool> = unsaved
                .iter()
                .map(|page| st.save(app, *page, view))
                .collect();
            match sent.iter().position(|sent| !sent) {
                None => st.saving_to_leave = unsaved,
                Some(refused) => {
                    app.nav.stay();
                    st.go = Some(unsaved[refused]);
                }
            }
        }
        None => {}
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Save,
    Discard,
    Stay,
}

fn leave(ctx: &egui::Context, app: &mut AppCtx) {
    if let Then::Preview { server, role } = app.nav.leave() {
        crate::screens::shell::preview::start(ctx, app, server, role);
    }
}
