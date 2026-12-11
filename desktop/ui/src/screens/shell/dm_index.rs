//! `/d` without a conversation (pages/DmIndexPage.tsx): back to the last
//! DM while it is listed, else the hint with "Neue Nachricht" (and
//! "Freund hinzufügen" while there is no DM).

use egui::{Rect, Ui, Vec2, pos2};
use gelabber_i18n::{dms, friends};

use super::state;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::Button;

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    let (loaded, dms, user, bootstrap) = app.client.with_state(|s| {
        (
            s.dms_loaded,
            s.dms.iter().map(|d| d.id).collect::<Vec<_>>(),
            s.me().map(|m| m.id),
            s.op("bootstrap").cloned(),
        )
    });
    let failed = super::home::bootstrap_failed(ui.ctx(), app.client, loaded);
    let last = state::memory(ui.ctx(), user).dm;
    if let Some(last) = last {
        if dms.contains(&last) {
            app.nav.replace(&format!("/d/{last}"));
            return;
        }
        if loaded {
            state::remember(ui.ctx(), user, |m| m.dm = None);
        }
    }
    if !loaded && failed {
        // `.p-6` around LoadError.
        let area = rect.shrink(24.0);
        let mut box_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let pending = matches!(bootstrap, Some(gelabber_client::OpState::Pending));
        if crate::widgets::load_error(&mut box_ui, dms::index_load_failed(), pending) {
            app.client.bootstrap();
        }
        return;
    }
    if !loaded {
        crate::widgets::skeleton::main(
            ui,
            rect,
            crate::widgets::skeleton::Kind::List,
            egui::Id::unique("dm-index-skeleton"),
        );
        return;
    }
    // `.dm-index-hint`: a column, 14 apart, centred, 460 wide with 32
    // padding. With no DM the heading, the hint and two buttons.
    let empty = dms.is_empty();
    let first = if empty {
        Block::single(ui, dms::index_empty(), text::TITLE, c.text)
    } else {
        Block::single(ui, dms::index_pick(), text::BODY.size(16.0), c.muted)
    };
    let hint = empty.then(|| {
        let style = text::BODY.size(16.0);
        let width = (rect.width() - 64.0).min(460.0 - 64.0);
        let mut job = text::job(dms::index_empty_hint(), style, c.muted, Some(width));
        job.halign = egui::Align::Center;
        Block::new(ui, job, style)
    });
    let mut new_message = Button::new(dms::new_message()).icon(Icon::Plus);
    if empty {
        new_message = new_message.primary();
    }
    let add_friend = empty.then(|| Button::new(friends::add_open()));
    let new_message_w = new_message.natural_width(ui);
    let add_friend_w = add_friend.as_ref().map(|b| b.natural_width(ui));
    let hint_h = hint.as_ref().map_or(0.0, |h| h.height() + 14.0);
    let total = first.height() + 14.0 + hint_h + 36.0;
    let mut top = rect.center().y - total / 2.0;
    first.paint(
        ui.painter(),
        pos2(rect.center().x - first.width() / 2.0, top),
    );
    top += first.height() + 14.0;
    if let Some(hint) = &hint {
        // Laid out centred: painted from its middle.
        hint.paint(ui.painter(), pos2(rect.center().x, top));
        top += hint_h;
    }
    // The buttons side by side, 8 apart, centred as one row.
    let row_w = new_message_w + add_friend_w.map_or(0.0, |w| w + 8.0);
    let at = Rect::from_min_size(
        pos2(rect.center().x - row_w / 2.0, top),
        Vec2::new(new_message_w, 36.0),
    );
    if ui.put(at, new_message).clicked() {
        super::dialogs::open_new_message(ui.ctx());
    }
    if let (Some(button), Some(w)) = (add_friend, add_friend_w) {
        let at = Rect::from_min_size(pos2(at.right() + 8.0, top), Vec2::new(w, 36.0));
        if ui.put(at, button).clicked() {
            super::friends::open_add(ui.ctx(), app.nav);
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;

    use crate::app::testkit::{
        FakeApi, click_role, launcher, wait_for_label, wait_for_path, wait_until_idle,
    };
    use crate::platform::paths::testing::TempConfig;

    /// GEL-261: with no DM, "Freund hinzufügen" beside "Neue Nachricht"
    /// opens the friends page on "Hinzufügen".
    #[test]
    fn without_a_dm_the_page_offers_to_add_a_friend() {
        let _config = TempConfig::new("dm-index-empty");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut h = launcher(&api, "/d");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_path(&mut h, "/d/friends");
        wait_for_label(&mut h, "Anfrage senden");
    }
}
