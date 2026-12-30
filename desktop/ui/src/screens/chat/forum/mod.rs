//! A forum's page under its header (GEL-272, web forums/ForumList.tsx): its
//! posts in rows, sorted and filtered, and "Neuer Beitrag". And what a post
//! has besides its messages: its menu and dialogs, and the bar of a closed
//! one.

mod card;
pub(super) mod chips;
pub(crate) mod edit;
mod grid;
pub(crate) mod menu;
pub(crate) mod new_post;
pub(super) mod stage;

use std::collections::HashMap;

use egui::{Rect, Sense, Ui, UiBuilder, vec2};
use gelabber_client::{
    Channel, ChannelKind, Client, ContentWarning, PostCard, PostQuery, PostSort, Timestamp,
};
use gelabber_i18n::forums as texts;
use uuid::Uuid;

use super::content::ContentAction;
use super::topic::{self, Topic};
use super::{Conversation, composer, mentions, notice};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::dialogs;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, space};
use crate::widgets::menu::{choice, small_width};
use crate::widgets::{Button, announce, hairline_h, skeleton};

const COLUMN: f32 = 860.0;
const HEADING: TextStyle = text::TITLE_SM;
const SORTS: [PostSort; 2] = [PostSort::Activity, PostSort::Newest];

/// How this device sorts every forum.
fn sort(ctx: &egui::Context) -> PostSort {
    SORTS[usize::from(prefs::get(ctx).newest_posts_first)]
}

/// Before `channel` is opened: a forum's posts are read in this device's
/// order at once.
pub(super) fn before_opening(ctx: &egui::Context, client: &Client, channel: Uuid) {
    if client.with_state(|s| s.forum(channel).is_some()) {
        client.sort_new_forums(channel, sort(ctx));
    }
}

/// What the page needs besides the forum.
pub(super) struct Page<'a> {
    pub conv: &'a Conversation,
    pub forum: &'a Channel,
    pub names: &'a HashMap<String, String>,
    pub channels: &'a mentions::Channels,
    pub guideline: Option<&'a Topic<'a>>,
    pub now: Timestamp,
}

impl Page<'_> {
    /// A media channel, whose posts show as a gallery (GEL-276).
    fn gallery(&self) -> bool {
        self.forum.kind == ChannelKind::Media
    }

    fn can_post(&self) -> bool {
        self.conv.can_send && (!self.gallery() || self.conv.can_send_files)
    }
}

/// What the posts' list holds in this frame.
struct List {
    query: PostQuery,
    cards: Vec<(PostCard, card::Shown)>,
    loaded: bool,
    loading: bool,
    loading_more: bool,
    failed: bool,
    more: bool,
}

impl List {
    fn read(app: &AppCtx, page: &Page) -> Self {
        app.client.with_state(|s| {
            let Some(list) = s.post_lists.get(&page.forum.id) else {
                return Self {
                    query: PostQuery::default(),
                    cards: Vec::new(),
                    loaded: false,
                    loading: true,
                    loading_more: false,
                    failed: false,
                    more: false,
                };
            };
            let shown = |post: &PostCard| {
                card::Shown::of(s, post, &page.forum.tags, page.names, page.channels)
            };
            let ids = list.pinned.iter().chain(&list.posts);
            Self {
                query: list.query.clone(),
                cards: ids
                    .filter_map(|id| s.posts.get(id))
                    .map(|post| (post.clone(), shown(post)))
                    .collect(),
                loaded: list.loaded,
                loading: list.loading,
                loading_more: list.loading_more,
                failed: list.error.is_some(),
                more: list.next.is_some(),
            }
        })
    }
}

/// The page in `rect`; what a press in the guideline asked for.
pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    rect: Rect,
    page: &Page,
) -> Option<ContentAction> {
    let forum = page.forum;
    let client = app.client;
    let list = List::read(app, page);
    // Another order chosen in another forum, or a tag that is gone.
    let kept = |tag: &Uuid| forum.tags.iter().any(|t| t.id == *tag);
    let wanted = PostQuery {
        sort: sort(ui.ctx()),
        tags: list.query.tags.iter().copied().filter(kept).collect(),
    };
    if wanted != list.query {
        client.set_post_query(forum.id, wanted.clone());
    }

    let mut query = wanted.clone();
    let mut open = None;
    let mut write = false;
    let mut action = None;
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(("gelabber-forum", forum.id))
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let most = if page.gallery() { grid::COLUMN } else { COLUMN };
            let width = (ui.available_width() - 40.0).clamp(0.0, most);
            let left = (ui.available_width() - width) / 2.0;
            ui.add_space(space::S3);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(left);
                controls::column(ui, width, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    let listed = !list.cards.is_empty() || !wanted.tags.is_empty();
                    write = tools(ui, page, listed, &mut query);
                    if !page.can_post() {
                        let conv = page.conv;
                        let note = if conv.can_send {
                            texts::list_no_files().into()
                        } else {
                            composer::read_only_note(
                                conv.held.as_deref(),
                                conv.only_roles.as_deref(),
                                conv.preview_writes,
                            )
                        };
                        said(ui, "read-only", &note, controls::HINT);
                        let rules = conv.server.filter(|_| conv.rules);
                        let label = gelabber_i18n::servers::rules_label();
                        if let Some(server) = rules
                            && ui.add(Button::new(label).small()).clicked()
                        {
                            crate::screens::shell::rules::open(ui.ctx(), server);
                        }
                    }
                    if !list.loaded {
                        if list.failed && !list.loading {
                            let at = ui.cursor().min;
                            if notice::load_error(ui, at, width, texts::list_failed(), false) {
                                client.reload_posts(forum.id);
                            }
                        } else {
                            skeleton::rows(ui, 4);
                        }
                        return;
                    }
                    if list.cards.is_empty() {
                        let filtered = !wanted.tags.is_empty();
                        write |= empty(ui, page, filtered, &mut action);
                        return;
                    }
                    open = if page.gallery() {
                        let covered = forum.content_warning == Some(ContentWarning::Spoiler);
                        let shown = prefs::get(ui.ctx()).spoilers.shown(page.conv.can_moderate);
                        grid::show(ui, app, forum.id, &list.cards, (covered, shown))
                    } else {
                        cards(ui, app, &list, page.now)
                    };
                    if list.failed {
                        let c = Theme::of(ui.ctx()).c;
                        let line = text::label(ui, texts::list_failed(), text::META, c.danger);
                        announce(&line, egui::Role::Alert, texts::list_failed());
                    }
                    if list.more {
                        let busy = list.loading_more.then_some(texts::list_loading_more());
                        let button = Button::new(texts::list_more()).pending(busy);
                        let more = ui.vertical_centered(|ui| ui.add(button)).inner;
                        if more.clicked() && busy.is_none() {
                            client.load_more_posts(forum.id);
                        }
                    }
                });
            });
            ui.add_space(24.0);
        });

    if query.sort != wanted.sort {
        prefs::update(ui.ctx(), |p| {
            p.newest_posts_first = query.sort == PostSort::Newest;
        });
    }
    if query != wanted {
        client.set_post_query(forum.id, query);
    }
    if let Some(server) = page.conv.server {
        if write {
            dialogs::open_new_post(ui.ctx(), server, forum.id);
        }
        if let Some(post) = open {
            app.nav.navigate(&format!("/s/{server}/c/{post}"));
        }
    }
    // The times of the last activity.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(60));
    action
}

/// "Neuer Beitrag" and the order where posts are `listed`, else the empty
/// page has the button, and the tags: between the two, or under them where
/// that is too narrow. Whether the button was pressed.
fn tools(ui: &mut Ui, page: &Page, listed: bool, query: &mut PostQuery) -> bool {
    const TAGS_FROM: f32 = 640.0;
    if !listed {
        return false;
    }
    let tags = &page.forum.tags;
    let filter = |ui: &mut Ui, query: &mut PostQuery| {
        if let Some(chosen) = chips::toggles(ui, texts::list_tags(), tags, &query.tags) {
            query.tags = chosen;
        }
    };
    let labels = [texts::list_sort_activity(), texts::list_sort_newest()];
    let selected = usize::from(query.sort == PostSort::Newest);
    let sort_width = small_width(ui, labels[selected]);
    let button = new_button(page);
    let button_width = button.natural_width(ui);
    let width = ui.available_width();
    let top = ui.cursor().min;
    let at = Rect::from_min_size(top, vec2(button_width, control::SM));
    let pressed = ui.put(at, button).clicked();
    let mut height = control::SM;
    let beside = width >= TAGS_FROM && !tags.is_empty();
    if beside {
        let left = at.right() + space::S3;
        let right = top.x + width - sort_width - space::S3;
        let min = egui::pos2(left, top.y + (control::SM - control::XS) / 2.0);
        let room = Rect::from_min_max(min, egui::pos2(right, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(room));
        filter(&mut child, query);
        height = height.max(child.min_rect().bottom() - top.y);
    }
    let min = egui::pos2(top.x + width - sort_width, top.y);
    let at = Rect::from_min_size(min, vec2(sort_width, control::SM));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(at).layout(layout));
    let id = egui::Id::unique(("gelabber-post-sort", page.forum.id));
    if let Some(chosen) = choice(&mut child, id, texts::list_sort(), &labels, selected) {
        query.sort = SORTS[chosen];
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, height)));
    if !beside && !tags.is_empty() {
        filter(ui, query);
    }
    pressed
}

fn new_button(page: &Page) -> Button<'static> {
    Button::new(texts::list_new())
        .icon(Icon::Plus)
        .primary()
        .small()
        .disabled(!page.can_post())
}

/// The posts with a fine line between them; the one pressed.
fn cards(ui: &mut Ui, app: &AppCtx, list: &List, now: Timestamp) -> Option<Uuid> {
    let mut open = None;
    let posts = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let theme = Theme::of(ui.ctx());
        for (i, (post, shown)) in list.cards.iter().enumerate() {
            if i > 0 {
                let (left, right) = (ui.cursor().left(), ui.max_rect().right());
                let line = egui::Rangef::new(left + card::TEXT_LEFT, right);
                hairline_h(ui.painter(), &theme, line, ui.cursor().top());
            }
            if card::show(ui, app.images, post, shown, now) {
                open = Some(post.id);
            }
        }
    });
    let named = ui.interact(
        posts.response.rect,
        posts.response.id.with("list"),
        Sense::hover(),
    );
    announce(&named, egui::Role::List, texts::list_posts());
    open
}

/// No posts at all, with the guideline and "Neuer Beitrag", or none with
/// the chosen tags; whether the button was pressed.
fn empty(ui: &mut Ui, page: &Page, filtered: bool, action: &mut Option<ContentAction>) -> bool {
    ui.add_space(36.0);
    let words = if filtered {
        texts::list_empty_filtered()
    } else {
        texts::list_empty()
    };
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 16.0;
        let c = Theme::of(ui.ctx()).c;
        let block = Block::wrapped(ui, words, HEADING, c.text, ui.available_width());
        let (at, heading) = ui.allocate_exact_size(block.size(), Sense::hover());
        block.paint(ui.painter(), at.min);
        announce(&heading, egui::Role::Heading, words);
        if filtered {
            return false;
        }
        if let Some(guideline) = page.guideline {
            ui.scope(|ui| {
                ui.set_max_width(560.0);
                *action = topic::framed(ui, guideline, f32::INFINITY);
            });
        }
        ui.add(new_button(page)).clicked()
    })
    .inner
}

/// A line of text that a screen reader reads.
fn said(ui: &mut Ui, id: &'static str, words: &str, style: TextStyle) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    controls::read_paragraph(ui, id, egui::Role::Label, words, style, c.muted, width);
}

/// In place of the composer of a closed post; "Wieder öffnen" for whoever
/// may.
pub(super) fn closed_bar(ui: &mut Ui, app: &AppCtx, rect: Rect, post: Uuid, may_open: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    crate::gradient::paint_page(ui.painter(), rect);
    let field = Rect::from_min_max(
        rect.min + vec2(16.0, 0.0),
        rect.max - vec2(16.0, composer::BOTTOM),
    );
    crate::toasts::set_anchor(ui.ctx(), field);
    ui.painter().rect(
        field,
        crate::theme::corner(theme.radius.lg),
        c.panel,
        egui::Stroke::new(1.0, c.border),
        egui::StrokeKind::Inside,
    );
    let mid = field.center().y;
    let lock = egui::pos2(field.left() + 14.0, mid - 8.0);
    crate::icons::paint(ui.painter(), Icon::Lock, lock, 16.0, c.muted);
    let op = format!("post_close:{post}");
    let busy = app
        .client
        .with_state(|s| matches!(s.op(&op), Some(gelabber_client::OpState::Pending)));
    let open = Button::new(texts::post_open()).small().disabled(busy);
    let button = if may_open {
        open.natural_width(ui)
    } else {
        0.0
    };
    let left = field.left() + 14.0 + 16.0 + 10.0;
    let room = field.right() - 14.0 - button - 10.0 - left;
    let note = text::line(ui, texts::post_closed(), text::BODY, c.muted, room);
    let at = Rect::from_min_size(egui::pos2(left, mid - note.height() / 2.0), note.size());
    note.paint(ui.painter(), at.min);
    let read = ui.interact(
        at,
        egui::Id::unique(("gelabber-post-closed", post)),
        Sense::hover(),
    );
    announce(&read, egui::Role::Status, texts::post_closed());
    if may_open {
        let at = Rect::from_min_size(
            egui::pos2(field.right() - 14.0 - button, mid - 16.0),
            vec2(button, 32.0),
        );
        if ui.put(at, open).clicked() {
            menu::set_closed(app.client, post, false);
        }
    }
}
