//! `Modal`: a centred window over the darkened page. Its head, with what it
//! is about beside the title ([`Modal::about`]), and its foot stay where they
//! are, what lies between them scrolls between soft edges, and it is never
//! higher than the app's window.
//!
//! The buttons that end a dialog are [`buttons`], called from the body: they
//! land in the footer, right-aligned, "Abbrechen" and then the main one. A
//! dialog of several steps names the one it shows with [`Modal::step`]; its
//! height glides and the contents cross over.

use egui::layers::ShapeIdx;
use egui::{
    Id, Margin, Order, Rect, Response, Sense, Shape, Ui, UiBuilder, UiKind, UiStackInfo, Vec2, pos2,
};

use super::float::{self, SIDE};
use super::motion::{self, Entrance};
use super::{Button, IconButton, hairline_h, scroll};
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, control, motion as times, space};

/// Between the card and the window's edge.
const WINDOW_GAP: f32 = 16.0;
/// The card's edge.
const EDGE: f32 = 1.0;
/// The head with the line under it.
const HEAD: f32 = 44.0;
/// Beside the title and what it is about.
const HEAD_GAP: f32 = 8.0;
/// Over and under the buttons of the foot.
const FOOT_GAP: f32 = 12.0;
/// The line, the buttons and the card's edge.
const FOOT: f32 = 1.0 + FOOT_GAP + control::FLOAT + FOOT_GAP + EDGE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModalWidth {
    /// 400px: a question, a choice.
    #[default]
    Default,
    /// 520px: a form.
    Wide,
    /// 640px.
    Large,
    /// 896px, and as tall as the window leaves, as [`ModalWidth::Page`].
    Sheet,
    /// 1152px, and as tall as the window leaves: the body gets all of the
    /// height and scrolls in itself.
    Page,
}

impl ModalWidth {
    fn px(self) -> f32 {
        match self {
            Self::Default => 400.0,
            Self::Wide => 520.0,
            Self::Large => 640.0,
            Self::Sheet => 896.0,
            Self::Page => 1152.0,
        }
    }
}

pub struct ModalOutput<R> {
    pub inner: R,
    /// Esc, "Schließen" or a backdrop click; with `dirty` input only Esc or
    /// "Schließen" once "Änderungen verwerfen?" was answered with yes.
    pub close_requested: bool,
}

#[must_use]
pub struct Modal<'a> {
    id: Id,
    title: &'a str,
    about: Option<&'a str>,
    padding: Margin,
    width: ModalWidth,
    dirty: bool,
    covered: bool,
    quick: bool,
    step: Option<usize>,
}

impl<'a> Modal<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, title: &'a str) -> Self {
        Self {
            id: Id::unique(("gelabber-modal", id)),
            title,
            about: None,
            padding: Margin::same(SIDE as i8),
            width: ModalWidth::Default,
            dirty: false,
            covered: false,
            quick: false,
            step: None,
        }
    }

    /// What it is about, muted beside the title: the channel, the person.
    pub fn about(mut self, subject: &'a str) -> Self {
        self.about = Some(subject).filter(|subject| !subject.is_empty());
        self
    }

    /// Its body starts and ends with rows from edge to edge
    /// ([`float::choice`]).
    pub fn rows(mut self) -> Self {
        self.padding.top = 6;
        self.padding.bottom = 8;
        self
    }

    /// Its body starts with [tabs](super::tabs::tabs), right under its head.
    pub fn tabs(mut self) -> Self {
        self.padding.top = 2;
        self
    }

    /// Its body starts with the search over a list
    /// ([`TextField::search`](super::TextField::search)).
    pub fn search(mut self) -> Self {
        self.padding.top = 0;
        self.padding.bottom = 6;
        self
    }

    /// A question that its title says: nothing between head and foot.
    pub fn empty(mut self, empty: bool) -> Self {
        if empty {
            self.padding = Margin::ZERO;
        }
        self
    }

    /// Opened by a shortcut to type into: it stands at once and high in the
    /// window, so that it grows downwards. It has no head and starts with its
    /// field ([`TextField::search`](super::TextField::search)): its title is
    /// only read out, and Esc or a click beside it closes it.
    pub fn quick(mut self) -> Self {
        self.quick = true;
        self.padding = Margin {
            bottom: 4,
            ..Margin::ZERO
        };
        self
    }

    /// The step it shows, counted from its first: another one crosses over
    /// from the right, an earlier one from the left.
    pub fn step(mut self, step: usize) -> Self {
        self.step = Some(step);
        self
    }

    pub fn width(mut self, width: ModalWidth) -> Self {
        self.width = width;
        self
    }

    /// With unsaved input a backdrop click does not close it, and Esc or
    /// "Schließen" ask first (modalClose.ts `requestClose`).
    pub fn dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }

    /// Another dialog is open over this one: Esc is that one's, and this one
    /// neither closes nor asks.
    pub fn covered(mut self, covered: bool) -> Self {
        self.covered = covered;
        self
    }

    /// `body` fills the padded body (the gaps are up to the caller) and may
    /// put [`buttons`] in the footer; `footer` does the same for buttons that
    /// need nothing of what the body holds, from right to left.
    pub fn show<R>(
        self,
        ctx: &egui::Context,
        body: impl FnOnce(&mut Ui) -> R,
        footer: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ModalOutput<R> {
        crate::theme::on_page(ctx, || self.draw(ctx, body, footer))
    }

    fn draw<R>(
        self,
        ctx: &egui::Context,
        body: impl FnOnce(&mut Ui) -> R,
        footer: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ModalOutput<R> {
        let theme = Theme::of(ctx);
        let c = theme.c;
        let screen = ctx.content_rect();
        let mut inner = None;
        // What it asks for, higher than the window or not, and whether it
        // has a footer: known after the first pass.
        let size_id = self.id.with("size");
        let (wanted, has_footer) = ctx
            .data(|d| d.get_temp::<(f32, bool)>(size_id))
            .unwrap_or((200.0, footer.is_some()));
        // Focus starts on the first focusable element, the close button,
        // unless the body asks for its own (`autoFocus`, `initialFocus`).
        let first = super::field::mounted(ctx, self.id.with("mounted"));
        // "Änderungen verwerfen?" is open over it: the Esc is the question's.
        let asking_id = self.id.with("discard");
        let mut asking =
            !first && !self.covered && ctx.data(|d| d.get_temp::<bool>(asking_id)).unwrap_or(false);
        let mut close = !asking && !self.covered && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let area = egui::Area::new(self.id)
            .order(Order::Foreground)
            .fixed_pos(screen.min);
        // Like a modal <dialog>: what is under it takes no clicks or Tab.
        ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
        super::opener::dialog_shown(ctx, area.layer());
        area.fade_in(false).show(ctx, |ui| {
            // The first shape is the backdrop's (`motion::shown`).
            ui.painter().add(Shape::Noop);
            let quick = self.quick;
            let shown = motion::shown(ctx, ui.layer_id(), Entrance::Rise { quick });
            let backdrop = ui.allocate_rect(screen, Sense::click());
            let width = self.width.px().min(screen.width() - 2.0 * WINDOW_GAP);
            let max_h = screen.height() - 2.0 * WINDOW_GAP;
            let page = matches!(self.width, ModalWidth::Sheet | ModalWidth::Page);
            let height = if page { max_h } else { wanted.min(max_h) };
            let mut place = Rect::from_center_size(screen.center(), Vec2::new(width, height));
            if quick {
                let top = screen.bottom() - WINDOW_GAP - quick_height(ctx);
                place = Rect::from_min_size(pos2(place.left(), top), place.size());
            }
            // A new height glides; the contents are laid out for the end.
            let card = motion::moved_rect(ctx, self.id.with("card"), place, times::PANEL);
            let card = super::snap(ctx, card);
            if backdrop.clicked()
                && !self.dirty
                && !self.covered
                && !ui.input(|i| i.pointer.interact_pos().is_some_and(|p| card.contains(p)))
            {
                close = true;
            }
            let painter = ui.painter().clone();
            float::frame(&painter, &theme, card, shown.surface);
            ui.multiply_opacity(shown.content);
            let painter = ui.painter().clone();
            let head = if quick {
                // Its field stands for the title, but not for a screen reader.
                let heading = ui.interact(
                    Rect::from_min_size(card.min, Vec2::new(card.width(), 1.0)),
                    ui.scope_id().with("modal-title"),
                    Sense::hover(),
                );
                super::announce(&heading, egui::Role::Heading, self.title);
                0.0
            } else {
                self.head(ui, &painter, card, width)
            };
            let close_rect = Rect::from_min_size(
                pos2(
                    card.right() - EDGE - 8.0 - control::XS,
                    card.top() + EDGE + (HEAD - 1.0 - control::XS) / 2.0,
                ),
                Vec2::splat(control::XS),
            );
            let focus_before = ctx.memory(|m| m.focused());
            let body_top = card.top() + EDGE + head;
            let below = if has_footer { FOOT } else { EDGE };
            let outer = ctx.data_mut(|d| {
                let outer = d.get_temp::<Slot>(slot_id());
                d.insert_temp(slot_id(), Slot::new(card));
                outer
            });
            // Ends where the shown card ends, also on the way to its height.
            let view = Rect::from_min_max(
                pos2(card.left() + EDGE, body_top),
                pos2(card.right() - EDGE, card.bottom() - below),
            );
            let step = self.step;
            let step_id = self.id.with("step");
            let widest = float::set_widest(ctx, 0.0);
            let mut content = 0.0;
            if page {
                let mut room = view - self.padding;
                if self.width == ModalWidth::Sheet {
                    // A list, which runs on to the edge.
                    room.max.y = view.max.y;
                }
                ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
                    float::inside(ui, self.id, card, |ui| {
                        inner = Some(motion::steps(ui, step_id, step, body));
                    });
                });
            } else {
                // The height the body gets once the card stands.
                let room = (height - (body_top - card.top()) - below).max(0.0);
                let mut area_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(view.min, Vec2::new(view.width(), room))),
                );
                area_ui.shrink_clip_rect(view);
                let area = egui::ScrollArea::vertical()
                    .id_salt(self.id.with("body"))
                    .max_height(room)
                    .min_scrolled_height(room)
                    .auto_shrink([false, true]);
                let out = scroll::soft(&mut area_ui, area, c.elevated, 0.0, |ui| {
                    float::inside(ui, self.id, card, |ui| {
                        egui::Frame::NONE.inner_margin(self.padding).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            inner = Some(motion::steps(ui, step_id, step, body));
                        });
                    });
                });
                content = out.content_size.y;
            }
            float::set_widest(ctx, widest);
            if let Some(add) = footer {
                self::footer(ui, |ui| add(ui));
            }
            let slot = ctx.data_mut(|d| {
                let slot = d.get_temp::<Slot>(slot_id());
                match outer {
                    Some(outer) => {
                        d.insert_temp(slot_id(), outer);
                    }
                    None => d.remove::<Slot>(slot_id()),
                }
                slot
            });
            let filled = slot.is_some_and(|slot| slot.filled);
            // A question that is all title needs one line, not two.
            if filled && content > 1.0 || filled && page {
                let y = card.bottom() - FOOT;
                hairline_h(ui.painter(), &theme, view.x_range(), y);
            }
            // Last in the Tab order, as it is last in the DOM; focused
            // first only when the dialog asked for nothing else.
            if !quick {
                let close_button = ui.add(
                    IconButton::new(Icon::Close, gelabber_i18n::common::close())
                        .icon_size(icons::MD)
                        .at(close_rect),
                );
                if first && ctx.memory(|m| m.focused()) == focus_before {
                    close_button.request_focus();
                }
                close |= close_button.clicked();
            }
            let measured = body_top - card.top() + content + below;
            if (measured - wanted).abs() > 0.5 && !page || filled != has_footer {
                ctx.data_mut(|d| d.insert_temp(size_id, (measured, filled)));
                ctx.request_discard("modal height"); // i18n-ok
            }
        });
        // Esc or "Schließen" with unsaved input (a backdrop click does not
        // close then): asked first, with the web's DISCARD_CHANGES.
        if close && self.dirty {
            close = false;
            asking = true;
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if asking
            && let Some(discard) = crate::screens::shell::overlays::confirm::dialog(
                ctx,
                gelabber_i18n::chat::discard_title(),
                Some(gelabber_i18n::chat::discard_message()),
                gelabber_i18n::chat::discard_confirm(),
                false,
                false,
            )
        {
            asking = false;
            close = discard;
        }
        ctx.data_mut(|d| d.insert_temp(asking_id, asking));
        ModalOutput {
            inner: inner.expect("modal body ran"),
            close_requested: close,
        }
    }
}

/// How high a [`Modal::quick`] gets at most.
pub fn quick_height(ctx: &egui::Context) -> f32 {
    let room = ctx.content_rect().height() - 2.0 * WINDOW_GAP;
    room.min((room * 0.6 + 200.0).round())
}

impl Modal<'_> {
    /// The title with what it is about beside it, and the line under them;
    /// how high that is. A title too long for its line goes on in the next.
    fn head(&self, ui: &Ui, painter: &egui::Painter, card: Rect, width: f32) -> f32 {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let style = text::BODY.weight(600.0).line_height(1.3);
        // Beside the close button.
        let room = width - 2.0 * EDGE - SIDE - HEAD_GAP - control::XS - 8.0;
        let title = match self.about {
            Some(_) => text::line(ui, self.title, style, c.text, room),
            None => Block::wrapped(ui, self.title, style, c.text, room),
        };
        let high = HEAD.max(title.height() + 25.0);
        let left = card.left() + EDGE + SIDE;
        let mid = card.top() + EDGE + (high - 1.0) / 2.0;
        let at = pos2(left, mid - title.height() / 2.0);
        title.paint(painter, at);
        let heading = ui.interact(
            Rect::from_min_size(at, title.size()),
            ui.scope_id().with("modal-title"),
            Sense::hover(),
        );
        super::announce(&heading, egui::Role::Heading, self.title);
        let rest = room - title.width() - HEAD_GAP;
        if let Some(about) = self.about.filter(|_| rest > 24.0) {
            let block = text::line(ui, about, text::UI.weight(400.0), c.muted, rest);
            let at = pos2(
                left + title.width() + HEAD_GAP,
                at.y + style.baseline() - text::UI.weight(400.0).baseline(),
            );
            block.paint(painter, at);
            let subject = ui.interact(
                Rect::from_min_size(at, block.size()),
                ui.scope_id().with("modal-about"),
                Sense::hover(),
            );
            super::announce(&subject, egui::Role::Label, about);
        }
        let y = card.top() + EDGE + high - 1.0;
        hairline_h(painter, &theme, card.left() + EDGE..=card.right() - EDGE, y);
        high
    }
}

/// The footer of the dialog being drawn.
#[derive(Clone, Copy)]
struct Slot {
    row: Rect,
    card: Rect,
    filled: bool,
}

impl Slot {
    fn new(card: Rect) -> Self {
        let bottom = card.bottom() - EDGE - FOOT_GAP;
        let side = EDGE + SIDE;
        Self {
            row: Rect::from_min_max(
                pos2(card.left() + side, bottom - control::FLOAT),
                pos2(card.right() - side, bottom),
            ),
            card,
            filled: false,
        }
    }
}

fn slot_id() -> Id {
    Id::unique("gelabber-modal-footer")
}

const FOOTER_TAG: &str = "gelabber-footer"; // i18n-ok

/// Whether `ui` is a dialog's footer.
pub(super) fn in_footer(ui: &Ui) -> bool {
    ui.stack()
        .iter()
        .any(|node| node.tags().contains(FOOTER_TAG))
}

/// The dialog's footer, which stays in sight however long the body is: a
/// row from right to left. Called from the body, once. Outside a dialog the
/// row comes where the text is.
pub fn footer<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let slot = ctx.data(|d| d.get_temp::<Slot>(slot_id()));
    let Some(slot) = slot else {
        let size = Vec2::new(ui.available_width(), control::MD);
        return ui
            .allocate_ui_with_layout(size, layout, |ui| {
                ui.spacing_mut().item_spacing.x = space::S2;
                content(ui)
            })
            .inner;
    };
    ctx.data_mut(|d| {
        d.insert_temp(
            slot_id(),
            Slot {
                filled: true,
                ..slot
            },
        )
    });
    let next = |ui: &Ui| -> ShapeIdx { ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx()) };
    let info = UiStackInfo::new(UiKind::GenericArea).with_tag(FOOTER_TAG);
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(slot.row)
            .layout(layout)
            .ui_stack_info(info),
    );
    row.set_clip_rect(slot.card);
    row.spacing_mut().item_spacing.x = space::S2;
    let from = next(&row);
    let out = content(&mut row);
    motion::stands(&ctx, from..next(&row));
    out
}

/// What was pressed in a dialog's footer.
pub struct Buttons {
    pub main: Response,
    pub cancel: Response,
    pub side: Option<Response>,
}

/// The footer of a dialog that asks for something: right-aligned
/// "Abbrechen" and then `main`, whose word crosses over when it changes, and
/// at most one more action at the left edge.
pub fn buttons(ui: &mut Ui, main: Button<'_>, side: Option<Button<'_>>) -> Buttons {
    footer(ui, |ui| {
        let main = ui.add(main);
        let cancel = ui.add(Button::new(gelabber_i18n::common::cancel()).ghost());
        let side = side.map(|button| self::side(ui, button));
        Buttons { main, cancel, side }
    })
}

/// The one more action at the left edge of a [`footer`], added last.
pub fn side(ui: &mut Ui, button: Button<'_>) -> Response {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.with_layout(layout, |ui| {
        let room = ui.available_width();
        ui.add(button.max_width(room))
    })
    .inner
}

/// A dialog was open in the last frame. Like a modal `<dialog>`, it covers
/// the page: a file dropped on the window is the dialog's, never the
/// chat's or the settings page's under it.
pub fn any_open(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that scrolls is as wide as one that does not: its fields end
    /// where the footer's buttons do.
    #[test]
    fn a_body_that_scrolls_keeps_its_width() {
        let widths = [100.0, 2000.0].map(|height| {
            let mut harness = egui_kittest::Harness::builder()
                .with_size(Vec2::new(1280.0, 800.0))
                .with_context_setup(|ctx| {
                    crate::fonts::install(ctx);
                    crate::theme::set(ctx, Theme::dark());
                })
                .build_ui_state(
                    |ui, width: &mut f32| {
                        let modal = Modal::new("modal-width", "Titel");
                        let body = |ui: &mut Ui| {
                            let width = ui.available_width();
                            ui.allocate_space(Vec2::new(width, height));
                            width
                        };
                        *width = modal.show(ui.ctx(), body, None).inner;
                    },
                    0.0,
                );
            harness.run_steps(4);
            *harness.state()
        });
        assert!(widths[0] > 0.0);
        assert_eq!(widths[0], widths[1]);
    }

    #[derive(Default)]
    struct Dialog {
        height: f32,
        step: Option<usize>,
        saved: bool,
    }

    /// A window of `size` with a dialog whose body is `height` high.
    fn dialog<'a>(size: Vec2, height: f32) -> egui_kittest::Harness<'a, Dialog> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(size)
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, dialog: &mut Dialog| {
                    let mut modal = Modal::new("dialog", "Kanal erstellen");
                    if let Some(step) = dialog.step {
                        modal = modal.step(step);
                    }
                    modal.show(
                        ui.ctx(),
                        |ui| {
                            ui.allocate_space(Vec2::new(ui.available_width(), dialog.height));
                            ui.add(Button::new("Unten"));
                            let main = Button::new("Erstellen").primary();
                            dialog.saved |= buttons(ui, main, None).main.clicked();
                        },
                        None,
                    );
                },
                Dialog {
                    height,
                    ..Default::default()
                },
            );
        harness.run_steps(20);
        harness
    }

    /// However long a dialog is and however small the window: its title and
    /// its buttons are in sight, and the end of its body is reached.
    #[test]
    fn a_long_dialog_keeps_its_buttons_in_sight() {
        use egui_kittest::kittest::Queryable as _;
        for size in [Vec2::new(1280.0, 720.0), Vec2::new(480.0, 360.0)] {
            let mut harness = dialog(size, 2000.0);
            let window = Rect::from_min_size(egui::Pos2::ZERO, size);
            for label in ["Kanal erstellen", "Erstellen", "Abbrechen", "Schließen"] {
                let rect = harness.get_by_label(label).rect();
                assert!(window.contains_rect(rect), "{label} at {rect:?}");
            }
            harness.get_by_label("Erstellen").click();
            harness.run_steps(2);
            assert!(harness.state().saved, "the main button takes the click");
            harness.get_by_label("Unten").focus();
            harness.run_steps(30);
            let (end, footer) = (
                harness.get_by_label("Unten"),
                harness.get_by_label("Erstellen"),
            );
            assert!(
                end.rect().bottom() <= footer.rect().top(),
                "{:?}",
                end.rect()
            );
            assert!(end.rect().top() > 40.0, "{:?}", end.rect());
        }
    }

    /// The card glides to the height of the next step; the main button
    /// stands at its end all the way.
    #[test]
    fn a_dialog_glides_to_the_height_of_its_next_step() {
        use egui_kittest::kittest::Queryable as _;
        let foot =
            |h: &egui_kittest::Harness<'_, Dialog>| h.get_by_label("Erstellen").rect().bottom();
        let size = Vec2::new(1280.0, 720.0);
        let mut harness = dialog(size, 100.0);
        harness.state_mut().step = Some(0);
        harness.run_steps(3);
        let start = foot(&harness);
        *harness.state_mut() = Dialog {
            height: 300.0,
            step: Some(1),
            saved: false,
        };
        harness.run_steps(4);
        let middle = foot(&harness);
        harness.run_steps(20);
        let end = foot(&harness);
        assert!((end - start - 100.0).abs() < 1.0, "{start} to {end}");
        assert!(
            start + 5.0 < middle && middle < end - 1.0,
            "{start} {middle} {end}"
        );

        let mut harness = dialog(size, 100.0);
        crate::screens::settings::prefs::update(&harness.ctx.clone(), |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        harness.run_steps(3);
        harness.state_mut().height = 300.0;
        harness.run_steps(2);
        assert_eq!(foot(&harness), end, "reduced motion: there at once");
    }
}
