//! The list of pages beside a page of settings, grouped and scrolling, and
//! how a page comes in when another one is chosen. Where the window has no
//! room for the list beside the page, the list is a page of its own and
//! "Zurück" leads back to it: the caller draws [`PageNav`] into the page.
//! A search over it finds what the pages hold, in the list's place.

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::motion::{ease_out, moved_rect};
use super::{IconButton, count_badge, eased, focus_ring_inset, keyboard_focus, snap};
use crate::icons::Icon;
use crate::screens::layout::HEADER_HEIGHT;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, motion, space};

/// The height of the search field.
const FIELD: f32 = 37.0;

/// One page in the list.
#[derive(Clone, Debug)]
pub struct PageLink {
    pub id: &'static str,
    pub label: String,
    /// What waits there, in a badge; none at 0.
    pub count: u64,
    /// The page holds something unsaved or unread: a dot.
    pub dot: bool,
    /// What a screen reader says after the label, for the count or the dot.
    pub note: Option<String>,
}

impl PageLink {
    pub fn new(id: &'static str, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            count: 0,
            dot: false,
            note: None,
        }
    }
}

/// Pages that belong together, under a small label.
#[derive(Clone, Debug, Default)]
pub struct PageGroup {
    pub label: Option<String>,
    pub links: Vec<PageLink>,
}

/// Something the search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageHit {
    pub label: String,
    /// The page it is on.
    pub detail: String,
    /// What [`PageNavEvent::Found`] says when it is chosen.
    pub to: String,
}

/// The search over the list.
#[derive(Clone, Copy)]
pub struct PageSearch<'a> {
    /// Names the field, in it while it is empty.
    pub label: &'a str,
    /// Where nothing was found.
    pub nothing: &'a str,
    /// The hits for what was typed, the best first.
    pub find: &'a dyn Fn(&str) -> Vec<PageHit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageNavEvent {
    Open(&'static str),
    Found(String),
    /// The arrow in the head: out of the settings.
    Back,
}

#[must_use]
pub struct PageNav<'a> {
    id: Id,
    title: &'a str,
    back: &'a str,
    groups: &'a [PageGroup],
    current: Option<&'static str>,
    search: Option<PageSearch<'a>>,
}

/// What is typed in the search, while the list is shown.
#[derive(Clone, Debug, Default)]
struct Typed {
    query: String,
    /// The hit Enter opens.
    active: usize,
    /// The field had the focus then: Esc takes it before the frame starts.
    focused: bool,
    /// The frame it was shown in last: away from the list it is forgotten.
    frame: u64,
}

impl<'a> PageNav<'a> {
    /// `title` heads the list; `back` names the arrow before it.
    pub fn new(
        id: impl std::hash::Hash + std::fmt::Debug,
        title: &'a str,
        back: &'a str,
        groups: &'a [PageGroup],
    ) -> Self {
        Self {
            id: Id::unique(("gelabber-page-nav", id)),
            title,
            back,
            groups,
            current: None,
            search: None,
        }
    }

    pub fn search(mut self, search: PageSearch<'a>) -> Self {
        self.search = Some(search);
        self
    }

    pub fn current(mut self, page: Option<&'static str>) -> Self {
        self.current = page;
        self
    }

    /// Fills `ui.max_rect()`: the head, then the list, which scrolls.
    pub fn show(self, ui: &mut Ui) -> Option<PageNavEvent> {
        let theme = Theme::of(ui.ctx());
        let area = ui.max_rect();
        let mut event = None;
        let arrow = Rect::from_min_size(
            pos2(
                area.left() + space::S2,
                area.top() + (HEADER_HEIGHT - control::SM) / 2.0,
            ),
            egui::Vec2::splat(control::SM),
        );
        if ui
            .add(
                IconButton::new(Icon::Chevron, self.back)
                    .turned(1)
                    .at(arrow),
            )
            .clicked()
        {
            event = Some(PageNavEvent::Back);
        }
        let left = arrow.right() + space::S2;
        let title = crate::screens::shell::common::line(
            ui,
            self.title,
            text::UI.weight(600.0),
            theme.c.text,
            (area.right() - space::S3 - left).max(0.0),
        );
        let at = pos2(left, arrow.center().y - title.height() / 2.0);
        title.paint(ui.painter(), at);

        let mut top = area.top() + HEADER_HEIGHT;
        let mut hits = None;
        if let Some(search) = &self.search {
            let field = Rect::from_min_size(
                pos2(area.left() + space::S2, top),
                vec2(area.width() - 2.0 * space::S2, FIELD),
            );
            top = field.bottom() + space::S1;
            hits = self.field(ui, search, field, &mut event);
        }
        let list = Rect::from_min_max(pos2(area.left(), top), area.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(list));
        child.set_clip_rect(list.intersect(ui.clip_rect()));
        child.spacing_mut().scroll.floating_allocated_width = 0.0;
        egui::ScrollArea::vertical()
            .id_salt(self.id)
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                match (&hits, &self.search) {
                    (Some((hits, active)), Some(search)) => {
                        if let Some(to) = self.hits(ui, &theme, search, hits, *active) {
                            event = Some(PageNavEvent::Found(to));
                        }
                    }
                    _ => {
                        if let Some(id) = self.links(ui, &theme) {
                            event = Some(PageNavEvent::Open(id));
                        }
                    }
                }
            });
        if matches!(event, Some(PageNavEvent::Found(_))) {
            self.keep(ui, Typed::default());
        }
        event
    }

    fn keep(&self, ui: &Ui, typed: Typed) {
        ui.data_mut(|d| d.insert_temp(self.id.with("typed"), typed));
    }

    /// The search field, and the hits with the one Enter opens once
    /// something is typed. The arrows go through them, Esc empties the field.
    fn field(
        &self,
        ui: &mut Ui,
        search: &PageSearch<'_>,
        at: Rect,
        event: &mut Option<PageNavEvent>,
    ) -> Option<(Vec<PageHit>, usize)> {
        let ctx = ui.ctx().clone();
        let frame = ctx.cumulative_frame_nr();
        let mut typed = ui
            .data(|d| d.get_temp::<Typed>(self.id.with("typed")))
            .filter(|typed| typed.frame + 1 >= frame)
            .unwrap_or_default();
        typed.frame = frame;
        let id = super::field::field_id(self.id.with("search"));
        let focused = ctx.memory(|m| m.has_focus(id)) || typed.focused;
        let before = typed.query.clone();
        if focused && !typed.query.is_empty() {
            let none = egui::Modifiers::NONE;
            let key = |key| ctx.input_mut(|i| i.consume_key(none, key));
            if key(egui::Key::Escape) {
                typed.query.clear();
            }
            typed.active += usize::from(key(egui::Key::ArrowDown));
            typed.active -= usize::from(key(egui::Key::ArrowUp) && typed.active > 0);
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(at));
        let field = super::TextField::new(self.id.with("search"), &mut typed.query)
            .name(search.label)
            .placeholder(search.label)
            .show(&mut child);
        // Emptied by Esc, or left with Enter, the field keeps the focus.
        if focused && !field.response.has_focus() && (field.submitted || typed.query != before) {
            field.response.request_focus();
        }
        typed.focused = ctx.memory(|m| m.has_focus(id));
        if typed.query != before {
            typed.active = 0;
        }
        let query = typed.query.trim();
        if query.is_empty() {
            self.keep(ui, typed);
            return None;
        }
        let hits = (search.find)(query);
        typed.active = typed.active.min(hits.len().saturating_sub(1));
        if field.submitted
            && let Some(hit) = hits.get(typed.active)
        {
            *event = Some(PageNavEvent::Found(hit.to.clone()));
        }
        let active = typed.active;
        self.keep(ui, typed);
        Some((hits, active))
    }

    fn hits(
        &self,
        ui: &mut Ui,
        theme: &Theme,
        search: &PageSearch<'_>,
        hits: &[PageHit],
        active: usize,
    ) -> Option<String> {
        let c = &theme.c;
        let width = ui.available_width();
        if hits.is_empty() {
            let block = Block::single(ui, search.nothing, text::META, c.muted);
            let (rect, response) = ui.allocate_exact_size(vec2(width, control::SM), Sense::hover());
            let at = pos2(
                rect.left() + space::S4,
                rect.center().y - block.height() / 2.0,
            );
            block.paint(ui.painter(), at);
            super::announce(&response, egui::Role::Status, search.nothing);
            return None;
        }
        let mut opened = None;
        for (i, hit) in hits.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(width, control::LG), Sense::hover());
            let rect = row.shrink2(vec2(space::S2, 1.0));
            let id = self.id.with(("hit", &hit.to));
            let response = ui.interact(rect, id, Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &hit.label));
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(hit.detail.clone()));
            let on = i == active;
            let hover = eased(
                ui.ctx(),
                id.with("hover"),
                response.hovered() && !on,
                Color32::TRANSPARENT,
                c.hover,
            );
            let fill = if on { c.selected } else { hover };
            ui.painter()
                .rect_filled(rect, corner(theme.radius.sm), fill);
            if response.has_focus() && keyboard_focus(ui.ctx()) {
                focus_ring_inset(ui.painter(), rect, theme.radius.sm, theme);
            }
            if on {
                ui.scroll_to_rect(rect, None);
            }
            let room = rect.width() - 2.0 * space::S2;
            let line = crate::screens::shell::common::line;
            let label = line(ui, &hit.label, text::UI, c.text, room);
            // A page of its own is on no other.
            let detail =
                (!hit.detail.is_empty()).then(|| line(ui, &hit.detail, text::META, c.muted, room));
            let height = label.height() + detail.as_ref().map_or(0.0, Block::height);
            let at = pos2(rect.left() + space::S2, rect.center().y - height / 2.0);
            label.paint(ui.painter(), at);
            if let Some(detail) = detail {
                detail.paint(ui.painter(), at + vec2(0.0, label.height()));
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                opened = Some(hit.to.clone());
            }
        }
        opened
    }

    fn links(&self, ui: &mut Ui, theme: &Theme) -> Option<&'static str> {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        let top = ui.cursor().min;
        // The mark is painted under the labels once its row is known.
        let mark = ui.painter().add(egui::Shape::Noop);
        let mut marked = None;
        let mut opened = None;
        for (i, group) in self
            .groups
            .iter()
            .filter(|g| !g.links.is_empty())
            .enumerate()
        {
            ui.add_space(if i == 0 { space::S1 } else { space::S2 });
            if let Some(label) = &group.label {
                let block = Block::single(ui, label, text::GROUP, theme.c.muted);
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width, control::XS), Sense::hover());
                let at = pos2(
                    rect.left() + space::S4,
                    rect.center().y - block.height() / 2.0,
                );
                block.paint(ui.painter(), at);
                super::announce(&response, egui::Role::Heading, label);
            }
            for link in &group.links {
                let (row, _) = ui.allocate_exact_size(vec2(width, control::SM), Sense::hover());
                let rect = row.shrink2(vec2(space::S2, 0.0));
                if self.current == Some(link.id) {
                    marked = Some(rect);
                }
                if self.link(ui, theme, rect, link) {
                    opened = Some(link.id);
                }
            }
        }
        ui.add_space(space::S1);
        if let Some(rect) = marked {
            // The mark glides to a page clicked; the keyboard's is there at
            // once.
            let time = if keyboard_focus(&ctx) {
                0.0
            } else {
                motion::PANEL
            };
            let id = self.id.with("mark");
            let shown_before = ctx.data_mut(|d| {
                let seen = d.get_temp_mut_or_default::<Option<&'static str>>(id);
                std::mem::replace(seen, self.current)
            });
            // Without what the list has scrolled.
            let place = rect.translate(-top.to_vec2());
            let at = moved_rect(&ctx, id, place, time).translate(top.to_vec2());
            ui.painter().set(
                mark,
                egui::Shape::rect_filled(snap(&ctx, at), corner(theme.radius.sm), theme.c.selected),
            );
            if shown_before != self.current {
                ui.scroll_to_rect(rect.expand2(vec2(0.0, control::SM)), None);
            }
        }
        opened
    }

    fn link(&self, ui: &Ui, theme: &Theme, rect: Rect, link: &PageLink) -> bool {
        let ctx = ui.ctx();
        let c = &theme.c;
        let id = self.id.with(link.id);
        let on = self.current == Some(link.id);
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &link.label));
        ctx.accesskit_node_builder(id, |node| {
            if on {
                node.set_aria_current(egui::accesskit::AriaCurrent::Page);
            }
            if let Some(note) = &link.note {
                node.set_description(note.clone());
            }
        });
        let hover = eased(
            ctx,
            id.with("hover"),
            response.hovered() && !on,
            Color32::TRANSPARENT,
            c.hover,
        );
        let painter = ui.painter();
        painter.rect_filled(rect, corner(theme.radius.sm), hover);
        if response.has_focus() {
            if keyboard_focus(ctx) {
                focus_ring_inset(painter, rect, theme.radius.sm, theme);
            }
            if response.gained_focus() {
                ui.scroll_to_rect(rect, None);
            }
        }
        let mut right = rect.right() - space::S2;
        if link.count > 0 {
            let at = pos2(right, rect.center().y + 9.0);
            let count = u32::try_from(link.count).unwrap_or(u32::MAX);
            right = count_badge(painter, ui, at, count, None).left() - space::S2;
        }
        if link.dot {
            let at = pos2(right - 4.0, rect.center().y);
            painter.circle_filled(at, 3.0, c.text);
            right -= space::S3;
        }
        let color = if on || response.hovered() {
            c.text
        } else {
            c.muted
        };
        let left = rect.left() + space::S2;
        let room = (right - left).max(0.0);
        let block = crate::screens::shell::common::line(ui, &link.label, text::UI, color, room);
        block.paint(painter, pos2(left, rect.center().y - block.height() / 2.0));
        if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.clicked()
    }
}

/// "Zurück" to the list or to the page before, in a page's header, where the
/// channel list's button stands on other pages.
pub fn back_button(ui: &mut Ui, page: Rect) -> bool {
    back_button_from(ui, page, 0.0)
}

/// How much further the title and "Zurück" stand where that button stays.
pub const BESIDE_TOGGLE: f32 = control::SM + space::S1;

/// [`back_button`], `lead` further in.
pub fn back_button_from(ui: &mut Ui, page: Rect, lead: f32) -> bool {
    let at = Rect::from_min_size(
        pos2(
            page.left() + space::S3 + lead,
            page.top() + (HEADER_HEIGHT - control::SM) / 2.0,
        ),
        egui::Vec2::splat(control::SM),
    );
    let button = IconButton::new(Icon::Chevron, gelabber_i18n::common::back());
    ui.add(button.turned(1).at(at)).clicked()
}

/// How far a page chosen in the list has come in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrance {
    /// 0 while it starts, 1 once it is there.
    pub shown: f32,
    /// Where it stands beside its place, for the two levels of a narrow
    /// window: from the right going deeper, from the left coming back.
    pub shift: f32,
}

/// How far a page travels in a narrow window.
const TRAVEL: f32 = 48.0;

/// The entrance of `page` in the view `id`, which starts in the frame that
/// shows another page than the one before. `level` is how deep the page is
/// where list and page are two levels, `None` where they stand side by side.
pub fn enter(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    page: &'static str,
    level: Option<u8>,
) -> Entrance {
    #[derive(Clone, Copy)]
    struct Last {
        page: &'static str,
        level: Option<u8>,
        from: f32,
        since: f64,
        frame: u64,
    }
    let id = Id::unique(("gelabber-page-entrance", id));
    let (now, step) = ctx.input(|i| (i.time, f64::from(i.predicted_dt)));
    let frame = ctx.cumulative_frame_nr();
    let mut last = ctx
        .data(|d| d.get_temp::<Last>(id))
        // A view that was away starts with its page in place.
        .filter(|last| last.frame + 1 >= frame)
        .unwrap_or(Last {
            page,
            level,
            from: 0.0,
            since: f64::NEG_INFINITY,
            frame,
        });
    if last.page != page {
        let from = match (last.level, level) {
            (Some(a), Some(b)) if a < b => TRAVEL,
            (Some(a), Some(b)) if a > b => -TRAVEL,
            _ => 0.0,
        };
        last.from = from;
        last.page = page;
        last.since = if keyboard_focus(ctx) && from == 0.0 {
            f64::NEG_INFINITY
        } else {
            now - step
        };
    }
    last.level = level;
    last.frame = frame;
    ctx.data_mut(|d| d.insert_temp(id, last));
    let time = f64::from(motion::time(ctx, motion::PANEL));
    let t = if time > 0.0 {
        ((now - last.since) / time).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    if t < 1.0 {
        ctx.request_repaint();
    }
    let shown = ease_out(t);
    Entrance {
        shown,
        shift: last.from * (1.0 - shown),
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;

    const PAGES: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];

    struct Stand {
        page: &'static str,
        level: Option<u8>,
        shown: Vec<Entrance>,
    }

    fn harness(height: f32) -> Harness<'static, Stand> {
        Harness::builder()
            .with_size(vec2(224.0, height))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, stand: &mut Stand| {
                    let groups = [PageGroup {
                        label: Some("Gruppe".into()),
                        links: PAGES.iter().map(|id| PageLink::new(id, *id)).collect(),
                    }];
                    let nav = PageNav::new("test", "Titel", "Zurück", &groups);
                    if let Some(PageNavEvent::Open(id)) = nav.current(Some(stand.page)).show(ui) {
                        stand.page = id;
                    }
                    let entrance = enter(ui.ctx(), "test", stand.page, stand.level);
                    stand.shown.push(entrance);
                },
                Stand {
                    page: "a",
                    level: None,
                    shown: Vec::new(),
                },
            )
    }

    /// The page shown is in the list's view, also in a low window.
    #[test]
    fn the_current_page_scrolls_into_view() {
        let mut h = harness(240.0);
        h.run_steps(3);
        assert!(h.get_by_label("l").rect().top() > 240.0);
        h.state_mut().page = "l";
        h.run_steps(40);
        let last = h.get_by_label("l").rect();
        assert!(
            last.top() >= HEADER_HEIGHT && last.bottom() <= 240.0,
            "{last:?}"
        );
    }

    /// The hits stand in the list's place: the arrows go through them, Enter
    /// opens one, and Esc brings the list back.
    #[test]
    fn the_search_finds_and_opens_with_the_keyboard() {
        use egui::Key;
        #[derive(Default)]
        struct Found(Vec<String>);
        let mut h = Harness::builder()
            .with_size(vec2(224.0, 400.0))
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, found: &mut Found| {
                    let groups = [PageGroup {
                        label: None,
                        links: vec![PageLink::new("a", "Liste")],
                    }];
                    let find = |query: &str| {
                        let hit = |label: &str| PageHit {
                            label: label.into(),
                            detail: "Seite".into(),
                            to: format!("/{label}"),
                        };
                        ["Ton", "Tonhöhe", "Bild"]
                            .iter()
                            .filter(|l| l.to_lowercase().starts_with(&query.to_lowercase()))
                            .map(|l| hit(l))
                            .collect()
                    };
                    let nav = PageNav::new("find", "Titel", "Zurück", &groups).search(PageSearch {
                        label: "Suchen",
                        nothing: "Nichts gefunden",
                        find: &find,
                    });
                    if let Some(PageNavEvent::Found(to)) = nav.show(ui) {
                        found.0.push(to);
                    }
                },
                Found::default(),
            );
        h.run_steps(2);
        let typed = |h: &mut Harness<'static, Found>, text: &str| {
            h.get_by_label("Suchen").focus();
            h.run_steps(2);
            h.get_by_label("Suchen").type_text(text);
            h.run_steps(3);
        };
        typed(&mut h, "ton");
        assert!(h.query_by_label("Liste").is_none());
        h.get_by_label("Tonhöhe");
        h.key_press(Key::ArrowDown);
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(h.state().0, ["/Tonhöhe"]);
        h.get_by_label("Liste");

        typed(&mut h, "x");
        h.get_by_label("Nichts gefunden");
        h.key_press(Key::Escape);
        h.run_steps(3);
        h.get_by_label("Liste");
        assert_eq!(h.state().0.len(), 1);
    }

    /// Another page fades in and is under way in its first frame; one level
    /// deeper it comes from the right, and back from the left.
    #[test]
    fn a_chosen_page_comes_in() {
        let mut h = harness(800.0);
        h.run_steps(3);
        assert_eq!(h.state().shown.last().map(|e| e.shown), Some(1.0));
        h.get_by_label("c").click();
        h.run_steps(2);
        let first = *h.state().shown.last().expect("a frame");
        assert!(first.shown > 0.0 && first.shown < 1.0, "{first:?}");
        assert_eq!(first.shift, 0.0);
        h.run_steps(30);
        assert_eq!(h.state().shown.last().map(|e| e.shown), Some(1.0));

        h.state_mut().level = Some(1);
        h.run_steps(2);
        for (page, level, sign) in [("d", 2, 1.0), ("e", 1, -1.0)] {
            h.state_mut().page = page;
            h.state_mut().level = Some(level);
            h.run_steps(1);
            let entrance = h.state().shown.last().expect("a frame");
            assert!(entrance.shift * sign > 0.0, "{page}: {entrance:?}");
            h.run_steps(30);
        }
    }
}
