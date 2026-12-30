//! `Popover`: an elevated panel 6px under (or over) the control that opens
//! it, closed by Esc or a press outside; plus the menu rows inside it.
//!
//! It is never higher than the window: what is longer scrolls between soft
//! edges, and after the window shrank it moves back inside. It grows out of
//! the corner that touches its control and fades out where it stands.

use egui::{Id, Order, Pos2, Rect, Response, Sense, StrokeKind, Ui, Vec2, pos2, vec2};

use super::motion::{self, Entrance};
use super::{eased, scroll};
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

#[must_use]
pub struct Popover {
    id: Id,
    anchor: Rect,
    align_end: bool,
    min_width: f32,
    max_width: f32,
    /// `top-*`: over the anchor when it fits there.
    above: bool,
    takes_focus: bool,
    /// A submenu: the menu it opens beside (`submenuPosition`).
    beside: Option<Rect>,
    /// Presses here are not outside (an open submenu).
    inside: Option<Rect>,
    /// Inside the 1px border; 8 unless a popover sets its own.
    padding: f32,
    /// `matchAnchorWidth`: at least the anchor's width, past the 360 cap.
    anchor_width: bool,
    /// Between it and its anchor: 6, none at the pointer.
    gap: f32,
    /// Opened with the keyboard: it is there at once.
    still: bool,
}

/// Between a popover and the window's edge.
const WINDOW_GAP: f32 = 8.0;
/// Between a popover and its control.
const ANCHOR_GAP: f32 = 6.0;

/// `SUBMENU_INSET` of RowMenu.tsx: the submenu's padding and border, so its
/// first entry meets the entry that opened it.
const SUBMENU_INSET: f32 = 9.0;
const SUBMENU_GAP: f32 = 4.0;

impl Popover {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, anchor: Rect) -> Self {
        Self {
            id: Id::unique(("gelabber-popover", id)),
            anchor,
            align_end: false,
            min_width: 180.0,
            max_width: 360.0,
            above: false,
            takes_focus: true,
            beside: None,
            inside: None,
            padding: 8.0,
            anchor_width: false,
            gap: ANCHOR_GAP,
            still: false,
        }
    }

    /// Its corner at `pointer`, as a right click opens it.
    pub fn at(mut self, pointer: Pos2) -> Self {
        self.anchor = Rect::from_min_size(pointer, Vec2::ZERO);
        self.gap = 0.0;
        self
    }

    /// Without its movement: the keyboard opened it.
    pub fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// A submenu of the menu at `menu`, opened by the entry at `anchor`:
    /// right of the menu if it fits, else left, its first entry level with
    /// the anchor.
    pub fn beside(mut self, menu: Rect) -> Self {
        self.beside = Some(menu);
        self
    }

    /// A press in `rect` keeps it open, as one inside it does.
    pub fn also_inside(mut self, rect: Option<Rect>) -> Self {
        self.inside = rect;
        self
    }

    /// Whether the first control drawn as it opens takes the focus.
    pub fn takes_focus(mut self, takes: bool) -> Self {
        self.takes_focus = takes;
        self
    }

    /// `bottom-end`: right edges aligned.
    pub fn align_end(mut self) -> Self {
        self.align_end = true;
        self
    }

    /// `top-start` / `top-end`: over the anchor, under it only when it
    /// does not fit above.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    /// `.ui-popover`'s max-width of 360, where a popover sets its own.
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    /// Its own padding inside the border (the role picker's 12).
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    /// `matchAnchorWidth`: as wide as the anchor at least. The inline
    /// min-width wins over `.ui-popover`'s max-width of 360.
    pub fn match_anchor_width(mut self) -> Self {
        self.anchor_width = true;
        self.min_width = self.min_width.max(self.anchor.width());
        self
    }

    /// The list of a native `<select>` the web draws: the focus stays on
    /// its field instead of moving to the first option.
    pub fn select_list(mut self) -> Self {
        self.takes_focus = false;
        self
    }

    /// Shows the panel; returns `None` once it should close (Esc, a press
    /// outside), otherwise what `content` returned.
    pub fn show<R>(self, ctx: &egui::Context, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        crate::theme::on_page(ctx, || self.draw(ctx, content))
    }

    /// Where a popover of `size` goes in `screen`, and the corner of it at
    /// its control.
    fn place(&self, size: Vec2, screen: Rect) -> (Rect, Pos2) {
        let room = screen.shrink(WINDOW_GAP);
        let size = vec2(size.x, size.y.min(room.height()));
        let over = self.anchor.top() - self.gap - size.y;
        let under = self.anchor.bottom() + self.gap;
        // Over the control, right of the menu it belongs to.
        let mut above = false;
        let mut leftwards = self.align_end;
        let top = if self.beside.is_some() {
            self.anchor.top() - SUBMENU_INSET
        } else {
            above = if self.above {
                over >= room.top()
            } else {
                under + size.y > room.bottom()
            };
            if above { over } else { under }
        };
        let left = if let Some(menu) = self.beside {
            let right = menu.right() + SUBMENU_GAP;
            leftwards = right + size.x > room.right();
            if leftwards {
                menu.left() - SUBMENU_GAP - size.x
            } else {
                right
            }
        } else if self.align_end {
            self.anchor.right() - size.x
        } else {
            self.anchor.left()
        };
        let min = pos2(
            left.clamp(room.left(), (room.right() - size.x).max(room.left())),
            top.clamp(room.top(), (room.bottom() - size.y).max(room.top())),
        );
        let rect = Rect::from_min_size(min, size);
        let corner = pos2(
            if leftwards { rect.right() } else { rect.left() },
            if above { rect.bottom() } else { rect.top() },
        );
        (rect, corner)
    }

    fn draw<R>(self, ctx: &egui::Context, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let theme = Theme::of(ctx);
        let c = theme.c;
        let screen = ctx.content_rect();
        let size_id = self.id.with("size");
        // What the content asks for, higher than the window or not.
        let wanted: Vec2 = ctx
            .data(|d| d.get_temp(size_id))
            .unwrap_or(Vec2::new(self.min_width, 100.0));
        let (panel, corner_at) = self.place(wanted, screen);
        // `focusInside`: the frame it opens in (all passes of it), so the
        // content can take the focus as the web's autofocus does.
        let frame = ctx.cumulative_frame_nr();
        let seen_id = self.id.with("seen");
        let (opened, seen) = ctx
            .data(|d| d.get_temp::<(u64, u64)>(seen_id))
            .unwrap_or((0, 0));
        let opened = if seen == 0 || seen + 1 < frame {
            frame
        } else {
            opened
        };
        // A select's list inside a popover is a popover too: the outer
        // one's state comes back after it.
        let outer: Option<Focus> = ctx.data(|d| d.get_temp(opening_id()));
        ctx.data_mut(|d| {
            d.insert_temp(seen_id, (opened, frame.max(1)));
            d.insert_temp(
                opening_id(),
                if opened == frame && self.takes_focus {
                    Focus::Free
                } else if opened == frame {
                    Focus::Taken
                } else {
                    Focus::Shown
                },
            );
        });
        hold_keys(ctx, self.anchor);
        // The areas of the popovers drawn inside this one's content (a
        // select's list) come after this mark.
        let nested_from = ctx.data_mut(|d| {
            let list = d.get_temp_mut_or_default::<(u64, Vec<Rect>)>(areas_id());
            if list.0 != frame {
                *list = (frame, Vec::new());
            }
            list.1.len()
        });
        let mut out = None;
        let area = egui::Area::new(self.id)
            .order(Order::Foreground)
            .fixed_pos(panel.min)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                let entrance = if self.still {
                    Entrance::Still
                } else {
                    Entrance::From(corner_at)
                };
                let shown = motion::shown(ctx, ui.layer_id(), entrance);
                let painter = ui.painter().clone();
                let radius = corner(theme.radius.lg);
                painter.add(motion::faded(
                    theme.shadow_1.as_shape(panel, radius).into(),
                    shown.surface,
                ));
                painter.rect(
                    panel,
                    radius,
                    c.elevated.gamma_multiply(shown.surface),
                    super::line(ctx, c.border.gamma_multiply(shown.surface)),
                    StrokeKind::Inside,
                );
                ui.multiply_opacity(shown.content);
                // The padding above and below scrolls with the content, so
                // that this runs out at the panel's edge.
                let inset = self.padding + 1.0;
                let room = screen.height() - 2.0 * WINDOW_GAP - 2.0;
                let view = Rect::from_min_size(
                    panel.min + vec2(inset, 1.0),
                    vec2(
                        (panel.width() - 2.0 * inset).max(self.min_width - 2.0 * inset),
                        room,
                    ),
                );
                let outer: Option<Rect> = ctx.data(|d| d.get_temp(panel_id()));
                ctx.data_mut(|d| d.insert_temp(panel_id(), panel));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
                let area = egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room);
                let margin = egui::Margin::symmetric(0, self.padding.round() as i8);
                let scrolled = scroll::soft(&mut child, area, c.elevated, self.padding, |ui| {
                    egui::Frame::NONE
                        .inner_margin(margin)
                        .show(ui, content)
                        .inner
                });
                out = Some(scrolled.inner);
                ctx.data_mut(|d| d.insert_temp(panel_id(), outer.unwrap_or(Rect::NOTHING)));
                let width = scrolled.content_size.x + 2.0 * inset;
                let measured = Vec2::new(
                    if self.anchor_width {
                        width.min(self.max_width).max(self.min_width)
                    } else {
                        width.max(self.min_width).min(self.max_width)
                    },
                    scrolled.content_size.y + 2.0,
                );
                if (measured - wanted).length() > 0.5 {
                    ctx.data_mut(|d| d.insert_temp(size_id, measured));
                    ctx.request_discard("popover size"); // i18n-ok
                }
                ui.allocate_rect(panel, Sense::hover());
            });
        ctx.data_mut(|d| d.insert_temp(opening_id(), outer.unwrap_or(Focus::Shown)));
        // A press on a popover opened from this one's content is inside,
        // also where that one sticks out (a select's list near the end).
        let nested: Vec<Rect> = ctx.data_mut(|d| {
            let list = d.get_temp_mut_or_default::<(u64, Vec<Rect>)>(areas_id());
            let nested = list.1.get(nested_from..).unwrap_or_default().to_vec();
            list.1.push(area.response.rect);
            nested
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !area.response.rect.contains(p)
                        && !self.anchor.contains(p)
                        && !self.inside.is_some_and(|r| r.contains(p))
                        && !nested.iter().any(|r| r.contains(p))
                })
        });
        // Esc closes the innermost.
        if (escape && nested.is_empty()) || outside {
            None
        } else {
            out
        }
    }
}

/// Where the focus of the popover being drawn stands (Popover.tsx
/// `focusInside`: the element with `autoFocus`, else the first control).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    /// Not opening now, or no popover.
    Shown,
    /// Opening, and no control took the focus yet.
    Free,
    /// Opening, and a control took it.
    Taken,
}

fn opening_id() -> Id {
    Id::unique("gelabber-popover-opening")
}

/// The areas of the popovers drawn in a frame, in the order their drawing
/// ended (nested ones before the one they open from).
fn areas_id() -> Id {
    Id::unique("gelabber-popover-areas")
}

fn shown_id() -> Id {
    Id::unique("gelabber-popover-shown")
}

fn panel_id() -> Id {
    Id::unique("gelabber-popover-panel")
}

/// The panel of the popover whose content is being drawn, however far that
/// content has scrolled.
pub fn panel(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp(panel_id()))
        .unwrap_or(Rect::NOTHING)
}

/// The anchors of the popovers drawn in this frame or the one before:
/// open ones, wherever in the frame they are drawn.
fn shown(ctx: &egui::Context) -> Vec<Rect> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Vec<(u64, Rect)>>(shown_id()))
        .unwrap_or_default()
        .into_iter()
        .filter(|(at, _)| at + 1 >= frame)
        .map(|(_, anchor)| anchor)
        .collect()
}

/// What opens out of the page itself (the composer's tray) at the control
/// `anchor` owns the keys as a popover does: called while it is open.
pub fn hold_keys(ctx: &egui::Context, anchor: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<(u64, Rect)>>(shown_id());
        list.retain(|(at, _)| at + 1 >= frame);
        list.push((frame, anchor));
    });
}

/// Whether a submenu `width` wide has room right or left of the menu at
/// `menu`.
pub fn fits_beside(menu: Rect, width: f32, screen: Rect) -> bool {
    let room = screen.shrink(WINDOW_GAP);
    menu.right() + SUBMENU_GAP + width <= room.right()
        || menu.left() - SUBMENU_GAP - width >= room.left()
}

/// Whether a popover is open. Its Esc is its own to close it, as
/// Popover.tsx stops the key: the page's Esc (als gelesen markieren,
/// Vollbild beenden) waits for the next.
pub fn any_open(ctx: &egui::Context) -> bool {
    !shown(ctx).is_empty()
}

/// Whether a popover anchored at `anchor` is open: that control's tooltip
/// makes way for it.
pub fn open_at(ctx: &egui::Context, anchor: Rect) -> bool {
    shown(ctx).iter().any(|r| r.intersects(anchor))
}

fn focus_state(ctx: &egui::Context) -> Focus {
    ctx.data(|d| d.get_temp(opening_id()))
        .unwrap_or(Focus::Shown)
}

/// True while a popover draws its content in the frame it opened in.
pub fn opening(ctx: &egui::Context) -> bool {
    focus_state(ctx) != Focus::Shown
}

/// A control in a popover: the first one drawn as it opens takes the
/// focus. Called by the shared controls, so each popover gets it.
pub fn focus_first(response: &Response) {
    if focus_state(&response.ctx) == Focus::Free && response.sense.is_focusable() {
        response.request_focus();
        response
            .ctx
            .data_mut(|d| d.insert_temp(opening_id(), Focus::Taken));
    }
}

/// `autoFocus`: this control takes the focus as its popover opens, over
/// the first one.
pub fn autofocus(response: &Response) {
    if opening(&response.ctx) && response.sense.is_focusable() {
        response.request_focus();
        response
            .ctx
            .data_mut(|d| d.insert_temp(opening_id(), Focus::Taken));
    }
}

/// A row in a popover menu: optional 16px icon, label in `--lr-type-ui`,
/// hover fill, danger tone for destructive items.
pub fn menu_item(ui: &mut Ui, icon: Option<Icon>, label: &str, danger: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let tone = if danger { c.danger } else { c.text };
    let block = Block::single(ui, label, text::UI, tone);
    let lead = if icon.is_some() { 32.0 } else { 8.0 };
    let width = ui
        .available_width()
        .max(160.0)
        .max(lead + block.width() + 12.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    focus_first(&response);
    if ui.is_rect_visible(rect) {
        let fill = eased(
            ui.ctx(),
            response.id.with("hover"),
            response.hovered(),
            egui::Color32::TRANSPARENT,
            c.hover,
        );
        let painter = ui.painter();
        painter.rect_filled(rect, corner(theme.radius.sm), fill);
        if let Some(icon) = icon {
            let at = Pos2::new(rect.left() + 8.0, rect.center().y - 8.0);
            icons::paint(painter, icon, at, 16.0, tone);
        }
        let mid = rect.center().y - block.height() / 2.0;
        block.paint(painter, Pos2::new(rect.left() + lead, mid));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A popover counts as open in the frame after it was drawn too, so a
    /// page drawn before it (the chat under the call bar) leaves it the
    /// Esc; once it is gone, the Esc is the page's again.
    #[test]
    fn an_open_popover_is_known_before_it_is_drawn() {
        let ctx = egui::Context::default();
        let anchor = Rect::from_min_size(pos2(10.0, 10.0), Vec2::new(36.0, 36.0));
        let elsewhere = Rect::from_min_size(pos2(300.0, 10.0), Vec2::new(36.0, 36.0));
        let mut seen = Vec::new();
        for draw in [true, false, false] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                // As the frame starts: a popover sizing itself takes a
                // second pass.
                if ui.ctx().current_pass_index() == 0 {
                    seen.push((
                        any_open(ui.ctx()),
                        open_at(ui.ctx(), anchor),
                        open_at(ui.ctx(), elsewhere),
                    ));
                }
                if draw {
                    let _ = Popover::new("probe-open", anchor).show(ui.ctx(), |ui| {
                        menu_item(ui, None, "Eins", false);
                    });
                }
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            seen,
            [
                (false, false, false),
                (true, true, false),
                (false, false, false)
            ]
        );
    }

    /// A menu moves the focus to its first entry as it opens; a native
    /// `<select>`'s list leaves it on the field.
    #[test]
    fn a_select_list_leaves_the_focus_on_its_field() {
        for list in [false, true] {
            let ctx = egui::Context::default();
            let field = Id::unique("probe-field");
            let mut first = None;
            for open in [false, true, true] {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::new(200.0, 37.0));
                    let response = ui.interact(rect, field, Sense::click());
                    if !open {
                        response.request_focus();
                        return;
                    }
                    let mut popover = Popover::new(("probe", list), rect);
                    if list {
                        popover = popover.select_list();
                    }
                    let _ = popover.show(ui.ctx(), |ui| {
                        first = Some(menu_item(ui, None, "Eins", false).id);
                        menu_item(ui, None, "Zwei", false);
                    });
                });
                // No renderer here takes the font atlas upload.
                output.textures_delta.clear();
            }
            let focused = ctx.memory(|m| m.focused());
            if list {
                assert_eq!(focused, Some(field));
            } else {
                assert_eq!(focused, first);
            }
        }
    }

    /// A window of `size` with a long menu open at a button near its end.
    fn long_menu<'a>(size: Vec2) -> egui_kittest::Harness<'a, Option<usize>> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(size)
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, picked: &mut Option<usize>| {
                    let end = ui.ctx().content_rect().max;
                    let anchor = Rect::from_min_size(end - vec2(60.0, 60.0), vec2(36.0, 36.0));
                    let _ = Popover::new("long", anchor).above().show(ui.ctx(), |ui| {
                        for i in 0..40 {
                            if menu_item(ui, None, &format!("Eintrag {i}"), false).clicked() {
                                *picked = Some(i);
                            }
                        }
                    });
                },
                None,
            );
        harness.run_steps(20);
        harness
    }

    fn panel_of(harness: &egui_kittest::Harness<'_, Option<usize>>) -> Rect {
        let id = Id::unique(("gelabber-popover", "long"));
        harness.ctx.memory(|m| m.area_rect(id)).expect("the menu")
    }

    /// Every entry of a menu higher than the window can be reached and
    /// clicked, with the wheel and with the keyboard.
    #[test]
    fn a_long_menu_scrolls_inside_a_small_window() {
        use egui_kittest::kittest::Queryable as _;
        let size = vec2(480.0, 360.0);
        let mut harness = long_menu(size);
        let window = Rect::from_min_size(Pos2::ZERO, size);
        let panel = panel_of(&harness);
        assert!(window.contains_rect(panel), "{panel:?}");
        harness.hover_at(panel.center());
        harness.step();
        for _ in 0..40 {
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                source: egui::MouseWheelSource::Wheel,
                delta: vec2(0.0, -120.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(20);
        let last = harness.get_by_label("Eintrag 39").rect();
        assert!(panel.contains_rect(last), "{last:?} in {panel:?}");
        harness.get_by_label("Eintrag 39").click();
        harness.run_steps(2);
        assert_eq!(*harness.state(), Some(39));

        harness.get_by_label("Eintrag 0").focus();
        harness.run_steps(30);
        let first = harness.get_by_label("Eintrag 0").rect();
        assert!(
            panel.contains_rect(first),
            "the focus is in sight: {first:?}"
        );
    }

    #[test]
    fn a_menu_comes_back_inside_a_window_that_shrinks() {
        let mut harness = long_menu(vec2(1280.0, 720.0));
        let size = vec2(480.0, 360.0);
        harness.set_size(size);
        harness.run_steps(3);
        let panel = panel_of(&harness);
        let window = Rect::from_min_size(Pos2::ZERO, size);
        assert!(window.contains_rect(panel), "{panel:?}");
    }

    /// It grows out of the corner that touches its control.
    #[test]
    fn a_menu_grows_from_its_control() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let size = vec2(200.0, 100.0);
        let anchor = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(36.0, 36.0));
        let corner = |popover: Popover| {
            let (rect, corner) = popover.place(size, screen);
            assert!(screen.contains_rect(rect));
            corner - rect.min
        };
        assert_eq!(
            corner(Popover::new("a", anchor(20.0, 20.0))),
            vec2(0.0, 0.0)
        );
        let end = Popover::new("b", anchor(700.0, 20.0)).align_end();
        assert_eq!(corner(end), vec2(200.0, 0.0));
        let low = Popover::new("c", anchor(20.0, 550.0));
        assert_eq!(corner(low), vec2(0.0, 100.0), "no room under it");
        let menu = Rect::from_min_size(pos2(590.0, 100.0), vec2(200.0, 200.0));
        let beside = Popover::new("d", anchor(600.0, 120.0)).beside(menu);
        assert_eq!(corner(beside), vec2(200.0, 0.0), "no room right of it");
    }
}
