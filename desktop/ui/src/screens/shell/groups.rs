//! Groups of friends (GEL-311): whom "Neue Nachricht" picks ([`Pick`]),
//! and a group's own dialog, opened from its header: its name, which any
//! member changes, its members, friends to add and leaving.

use egui::{Ui, Vec2};
use gelabber_client::{GROUP_MAX_MEMBERS, GROUP_NAME_MAX, OpState};
use gelabber_i18n::{common, dms};
use uuid::Uuid;

use super::overlays::picker::{self, PickerState, Row, RowIcon};
use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Button, FormError, Modal, TextField};

/// The most people "Neue Nachricht" picks: a group's members but its
/// creator.
pub const PICK_MAX: usize = GROUP_MAX_MEMBERS - 1;

/// Whom "Neue Nachricht" picked, in order. One person, friend or not,
/// makes a DM; two to nine friends a group.
#[derive(Clone, Debug, Default)]
pub struct Pick {
    /// Each with whether they are a friend.
    chosen: Vec<(Uuid, bool)>,
}

/// What a pick makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Dm(Uuid),
    Group(Vec<Uuid>),
}

impl Pick {
    pub fn chosen(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.chosen.iter().map(|(id, _)| *id)
    }

    pub fn is_chosen(&self, id: Uuid) -> bool {
        self.chosen.iter().any(|(c, _)| *c == id)
    }

    /// Whether `id` can join the pick (or leave it): anyone alone, and
    /// beside others only friends among friends, nine at most.
    pub fn allows(&self, id: Uuid, friend: bool) -> bool {
        if self.is_chosen(id) || self.chosen.is_empty() {
            return true;
        }
        self.chosen.len() < PICK_MAX && friend && self.chosen.iter().all(|(_, f)| *f)
    }

    /// Picks `id`, or takes it back; one it does not allow stays out.
    pub fn toggle(&mut self, id: Uuid, friend: bool) {
        if let Some(at) = self.chosen.iter().position(|(c, _)| *c == id) {
            self.chosen.remove(at);
        } else if self.allows(id, friend) {
            self.chosen.push((id, friend));
        }
    }

    pub fn outcome(&self) -> Outcome {
        match self.chosen.as_slice() {
            [] => Outcome::Nothing,
            [(one, _)] => Outcome::Dm(*one),
            many => Outcome::Group(many.iter().map(|(id, _)| *id).collect()),
        }
    }

    pub fn full(&self) -> bool {
        self.chosen.len() >= PICK_MAX
    }
}

/// The group's dialog.
pub struct GroupDialog {
    pub group: Uuid,
    pub name: String,
    /// The name was sent and its answer is awaited.
    renaming: bool,
    picker: PickerState,
    pick: Pick,
    adding: bool,
    /// This dialog renamed or added: only then is a refusal its own, not
    /// one left from an earlier dialog of the group.
    asked_rename: bool,
    asked_add: bool,
}

/// Opens the dialog of `group`, its `name` (if it has one) filled in.
pub fn open(ctx: &egui::Context, group: Uuid, name: Option<String>) {
    super::overlays::opened(ctx);
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Group(Box::new(GroupDialog {
            group,
            name: name.unwrap_or_default(),
            renaming: false,
            picker: PickerState::with_list_max(200.0),
            pick: Pick::default(),
            adding: false,
            asked_rename: false,
            asked_add: false,
        })));
    });
}

/// Draws the group's dialog; false once it is closed, or the group is
/// gone.
pub fn dialog(ui: &mut Ui, app: &mut AppCtx, d: &mut GroupDialog) -> bool {
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    let Some((group, label)) = app
        .client
        .with_state(|s| s.group(d.group).map(|g| (g.clone(), s.group_label(g))))
    else {
        return false;
    };
    let rename_key = format!("group_rename:{}", d.group);
    let add_key = format!("group_add:{}", d.group);
    let (rename_state, add_state, friends) = app.client.with_state(|s| {
        let friends: Vec<(Uuid, String, Option<String>)> = s
            .friends
            .iter()
            .flat_map(|f| f.friends.iter())
            .filter(|f| !group.members.iter().any(|m| m.id == f.user.id))
            .map(|f| {
                let name = s.display_name(f.user.id, &f.user.name).to_owned();
                (f.user.id, name, f.user.avatar_url.clone())
            })
            .collect();
        (s.op(&rename_key).cloned(), s.op(&add_key).cloned(), friends)
    });
    let failed = |op: &Option<OpState>| match op {
        Some(OpState::Failed(e)) => Some(e.said().to_owned()),
        _ => None,
    };
    if d.renaming && !matches!(rename_state, Some(OpState::Pending)) {
        d.renaming = false;
    }
    if d.adding && !matches!(add_state, Some(OpState::Pending)) {
        d.adding = false;
        if matches!(add_state, Some(OpState::Done)) {
            d.pick = Pick::default();
        }
    }
    let room = GROUP_MAX_MEMBERS.saturating_sub(group.members.len());
    let found: Vec<&(Uuid, String, Option<String>)> = friends
        .iter()
        .filter(|(_, name, _)| picker::match_score(&d.picker.query, name).is_some())
        .collect();
    let rows: Vec<Row> = found
        .iter()
        .map(|(id, name, avatar)| {
            let checked = d.pick.is_chosen(*id);
            Row {
                label: name.clone(),
                detail: None,
                note: None,
                trailing: None,
                icon: RowIcon::Avatar {
                    id: Some(*id),
                    name: name.clone(),
                    url: avatar.clone(),
                    presence: None,
                },
                badge: gelabber_client::Badge::default(),
                checked: Some(checked),
                disabled: !checked && d.pick.chosen().count() >= room,
            }
        })
        .collect();
    let (mut save, mut add, mut leave, mut picked) = (false, false, false, None);
    let output = Modal::new("group", &label).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let error = failed(&rename_state).filter(|_| d.asked_rename && !d.renaming);
            let field = TextField::new("group-name", &mut d.name)
                .label(dms::group_name())
                .placeholder(dms::group_name_placeholder())
                .char_limit(GROUP_NAME_MAX)
                .error(error.as_deref())
                .show(ui);
            let entered =
                field.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(space::S1_5);
            let unchanged = d.name.trim() == group.name.as_deref().unwrap_or("");
            let button = Button::new(dms::group_rename())
                .small()
                .disabled(unchanged)
                .pending(d.renaming.then_some(common::save()));
            save = (ui.add(button).clicked() || entered) && !unchanged && !d.renaming;

            ui.add_space(space::S4);
            let members = format!(
                "{} ({})",
                dms::group_members(),
                dms::group_member_count(group.members.len())
            );
            text::label(ui, &members, text::UI.weight(600.0), c.text);
            ui.add_space(space::S1_5);
            for m in &group.members {
                let name = app
                    .client
                    .with_state(|s| s.display_name(m.id, m.shown_name()).to_owned());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                    super::common::avatar(
                        ui,
                        app.images,
                        rect,
                        Some(m.id),
                        &name,
                        m.avatar_url.as_deref(),
                        9.0,
                        1.0,
                        c.elevated,
                    );
                    text::label(ui, &name, text::UI, c.text);
                });
                ui.add_space(space::S1);
            }

            ui.add_space(space::S4);
            if room == 0 {
                text::label(ui, dms::group_full(), text::META, c.muted);
            } else {
                picked = picker::show(
                    ui,
                    app.images,
                    "group-add",
                    &mut d.picker,
                    dms::group_add(),
                    dms::new_message_placeholder(),
                    &rows,
                    dms::group_add_none(),
                    d.adding,
                );
                if let Some(error) = failed(&add_state).filter(|_| d.asked_add && !d.adding) {
                    ui.add_space(space::S1_5);
                    ui.add(FormError::new(&error));
                }
                ui.add_space(space::S1_5);
                let none = d.pick.chosen().next().is_none();
                let button = Button::new(dms::group_add_confirm())
                    .small()
                    .disabled(none)
                    .pending(d.adding.then_some(dms::group_add_confirm()));
                add = ui.add(button).clicked() && !none && !d.adding;
            }
            ui.add_space(space::S4);
            leave = ui
                .add(Button::new(dms::group_leave()).small().danger())
                .clicked();
        },
        None,
    );
    if let Some(i) = picked {
        d.pick.toggle(found[i].0, true);
    }
    if save {
        d.renaming = true;
        d.asked_rename = true;
        app.client.rename_group(d.group, d.name.clone());
    }
    if add {
        d.adding = true;
        d.asked_add = true;
        app.client.add_to_group(d.group, d.pick.chosen().collect());
    }
    if leave {
        super::overlays::ask(
            &ctx,
            super::overlays::confirm::Question::leave_group(d.group, &label),
        );
        return false;
    }
    !output.close_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// GEL-311: one person, friend or not, makes a DM; two or more friends
    /// a group; nine at most, and nobody beside someone who is no friend.
    #[test]
    fn one_person_makes_a_dm_and_two_to_nine_friends_a_group() {
        let mut pick = Pick::default();
        assert_eq!(pick.outcome(), Outcome::Nothing);
        pick.toggle(id(1), true);
        assert_eq!(pick.outcome(), Outcome::Dm(id(1)));
        pick.toggle(id(2), true);
        assert_eq!(pick.outcome(), Outcome::Group(vec![id(1), id(2)]));
        for n in 3..=9 {
            pick.toggle(id(n), true);
        }
        assert!(pick.full());
        assert!(!pick.allows(id(10), true));
        pick.toggle(id(10), true);
        assert_eq!(pick.outcome(), Outcome::Group((1..=9).map(id).collect()));
        // Taking one back makes room again.
        pick.toggle(id(4), true);
        assert!(pick.allows(id(10), true));

        // Someone who is no friend only alone.
        let mut alone = Pick::default();
        alone.toggle(id(20), false);
        assert_eq!(alone.outcome(), Outcome::Dm(id(20)));
        assert!(!alone.allows(id(1), true));
        alone.toggle(id(1), true);
        assert_eq!(alone.outcome(), Outcome::Dm(id(20)));
        let mut friends = Pick::default();
        friends.toggle(id(1), true);
        assert!(!friends.allows(id(20), false));
    }
}
