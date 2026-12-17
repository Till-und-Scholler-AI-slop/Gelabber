//! "Erweitert" (GEL-269): the account ID, which support asks for.

use egui::Ui;
use gelabber_client::User;
use gelabber_i18n::{common, settings as texts};

use super::controls::{self, RowButton};
use crate::screens::chat::clipboard;

#[derive(Default)]
pub struct State {
    copy: controls::Status,
}

pub fn area(ui: &mut Ui, user: &User, s: &mut State) {
    controls::group_legend(ui, texts::advanced_account_id(), None);
    controls::hint(ui, texts::advanced_account_id_hint());
    ui.add_space(12.0);
    let id = user.id.to_string();
    let status = s.copy.current(ui);
    let copy = controls::action_row(
        ui,
        &id,
        "",
        status
            .as_ref()
            .map(|(message, tone)| (message.as_str(), *tone)),
        Some(RowButton::new(texts::advanced_account_id_copy())),
    );
    if copy {
        if clipboard::copy(ui.ctx(), &id) {
            s.copy.success(ui, common::copied());
        } else {
            s.copy.error(ui, texts::about_app_copy_failed());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use egui::accesskit::Role;

    use crate::app::testkit::{FakeApi, LENA, click_role, launcher, wait_for_label};
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::chat::clipboard;

    thread_local! {
        static COPIED: RefCell<String> = const { RefCell::new(String::new()) };
    }

    #[test]
    fn the_account_id_can_be_copied() {
        let _config = TempConfig::new("settings-advanced");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/settings/advanced");
        wait_for_label(&mut harness, "Konto-ID kopieren");
        clipboard::set_copier(&harness.ctx, |_, text| {
            COPIED.with(|c| text.clone_into(&mut c.borrow_mut()));
            true
        });
        click_role(&mut harness, Role::Button, "Konto-ID kopieren");
        wait_for_label(&mut harness, "Kopiert");
        assert_eq!(COPIED.with(RefCell::take), LENA);
    }
}
