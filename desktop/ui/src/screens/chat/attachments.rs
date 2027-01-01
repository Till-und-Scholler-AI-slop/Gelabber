//! What a message carries besides text (components/Attachments.tsx,
//! imageBox.ts, download.ts, GifPicker.tsx `GifMessageButton`,
//! LinkPreviews.tsx; chat.css `.lr-attachments`, `.lr-gif`, `.lr-preview`):
//! pictures (or the box saying one did not load), text files as a card with
//! their first lines (`text_file`), audio with a player (`player`), every
//! other file as a download, GIFs and link previews, each sized before its
//! image arrives. A video plays in its row (`video_player`, GEL-271); where
//! it cannot, it is a download with "Öffnen", which fetches it into the
//! media cache and opens it in the system's program, as audio the player
//! cannot play; a direct video or audio link (GEL-159) opens in the system
//! browser.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_client::media_cache::safe_file_name;
use gelabber_client::store::UploadState;
use gelabber_client::{
    Attachment, Author, AuthorKind, DownloadError, FetchError, Gif, LinkPreview, Message,
    PreviewKind, Progress, Timestamp,
};
use gelabber_i18n::{chat as texts, common};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::images::{Fit, INLINE, ImageState, Images, cover_uv};
use crate::text::{Block, TextStyle};
use crate::theme::{Colors, Theme, contrast, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};

use super::pictures::{self, PICTURE_BOX, UNKNOWN_BOX_HEIGHT};
use super::player::{self, AudioAction, FilePlayer, VoiceRow};
use super::text_file::{self, TextCard};
use super::theme_card::ThemeCard;
use super::video_player::{self, VideoRow};

/// `DOWNLOAD_STARTED_MS`.
const DOWNLOAD_STARTED: f64 = 4.0;
/// `.lr-attachment-file` and a text card's head: one line of the name.
pub(super) const FILE_H: f32 = 36.0;
/// What [`FILE_H`] adds to the name's line or lines.
const FILE_PAD: f32 = FILE_H - FILE_STYLE.size * FILE_STYLE.line_height;
/// How much further in the name of an audio file starts: its button is
/// wider than the paperclip.
const PLAYER_INDENT: f32 = 6.0;
pub(super) const FILE_STYLE: TextStyle = crate::text::UI.weight(600.0);
pub(super) const SIZE_STYLE: TextStyle = crate::text::TIME;
/// The corners of a picture.
pub const RADIUS: f32 = 7.0;
/// `.lr-attachment-play`.
const PLAY_STYLE: TextStyle = crate::text::TIME.weight(600.0);
/// `.lr-spoiler-label`.
const SPOILER_STYLE: TextStyle = crate::text::UI.weight(600.0);
pub(super) const STATE_STYLE: TextStyle = crate::text::META;

pub fn is_image(content_type: &str) -> bool {
    matches!(
        content_type,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    )
}

/// What a file is called: a voice message by what it is, any other by its
/// name.
pub(super) fn label(att: &Attachment) -> String {
    match &att.voice {
        Some(voice) => voice.name(),
        None => att.filename.clone(),
    }
}

/// `formatSize` ([`crate::rules::format_size`]) of a size the server sent.
pub fn format_size(bytes: i64) -> String {
    crate::rules::format_size(bytes.max(0) as u64)
}

pub fn attachment_url(id: Uuid) -> String {
    format!("/api/attachments/{id}")
}

/// `attachmentDownloadUrl`.
pub fn download_url(id: Uuid) -> String {
    format!("{}?download=1", attachment_url(id))
}

/// The upload state's words (`UploadState`), none once it arrived.
pub fn upload_text(state: UploadState) -> Option<String> {
    match state {
        UploadState::Uploading { percent } => Some(texts::attachment_uploading(percent)),
        UploadState::Waiting => Some(texts::attachment_waiting().to_owned()),
        UploadState::Done => None,
    }
}

/// The upload state of a file's row, or how far a file fetched to open is
/// ([`Self::loading`]).
pub(super) struct Upload {
    /// The share along the bottom bar, 0 to 100.
    bar: Option<u8>,
    text: String,
    block: Block,
    /// Room for "100 %" from the start: the line keeps its width, and the
    /// name its line breaks, while the percents grow.
    room: f32,
}

impl Upload {
    fn layout(ui: &Ui, state: UploadState, color: Color32) -> Option<Self> {
        let text = upload_text(state)?;
        let block = Block::single(ui, &text, SIZE_STYLE, color);
        let room = match state {
            UploadState::Uploading { .. } => {
                let full = texts::attachment_uploading(100);
                Block::single(ui, &full, SIZE_STYLE, color).width()
            }
            _ => block.width(),
        };
        Some(Self {
            bar: share(state),
            text,
            block,
            room,
        })
    }

    /// A file fetched to open (GEL-271), in the upload state's place.
    fn loading(ui: &Ui, progress: Progress, color: Color32) -> Self {
        let text = texts::attachment_loading(progress.percent());
        let block = Block::single(ui, &text, SIZE_STYLE, color);
        let full = texts::attachment_loading(Some(100));
        let room = Block::single(ui, &full, SIZE_STYLE, color).width();
        Self {
            bar: progress.percent(),
            text,
            block,
            room,
        }
    }

    pub(super) fn room(&self) -> f32 {
        self.room
    }

    pub(super) fn height(&self) -> f32 {
        self.block.height()
    }

    /// The words at `at`, and the bar along the bottom of the file's `row`.
    pub(super) fn paint(&self, ui: &Ui, at: Pos2, row: Rect) {
        let inner = row.shrink(1.0);
        let clip = ui.painter().with_clip_rect(inner.intersect(ui.clip_rect()));
        self.block.paint(&clip, at);
        status(ui, Rect::from_min_size(at, self.block.size()), &self.text);
        paint_progress(ui, inner, 6.0, self.bar);
    }
}

/// The share of a file that is up, while it goes up.
fn share(state: UploadState) -> Option<u8> {
    match state {
        UploadState::Uploading { percent } => Some(percent),
        UploadState::Waiting | UploadState::Done => None,
    }
}

/// The share of a file that is up or down (`.lr-attachment-progress`): a
/// 3px bar along the bottom of `rect`, inside its rounded corners.
fn paint_progress(ui: &Ui, rect: Rect, radius: f32, share: Option<u8>) {
    let Some(percent) = share else {
        return;
    };
    let bar = Rect::from_min_size(
        pos2(rect.left(), rect.bottom() - 3.0),
        vec2(rect.width() * f32::from(percent) / 100.0, 3.0),
    );
    ui.painter()
        .with_clip_rect(bar.intersect(ui.clip_rect()))
        .rect_filled(rect, corner(radius), Theme::of(ui.ctx()).c.accent);
}

/// What a click on a piece asks for.
pub enum MediaAction {
    /// Open a picture large, with the message's others to step through.
    Open(Lightbox),
    /// A right click on a file: the message's menu, with what it offers for
    /// the file (GEL-132).
    Menu(Box<Attachment>),
    /// Write or change the alt text of a picture of my message (#575).
    EditAlt {
        message: Uuid,
        attachment: Uuid,
        name: String,
        text: Option<String>,
    },
    /// Open in the browser (a link preview).
    External(String),
    /// Fetch through the app's session and save where the user says, as `name`.
    Download {
        url: String,
        name: String,
    },
    /// Fetch into the media cache and open in the system's program for it
    /// ([`open_outside`], GEL-271).
    OpenOutside {
        id: Uuid,
        name: String,
    },
    /// Play, pause or go through an audio file.
    Audio(Uuid, AudioAction),
    /// Show more of a text file's lines in its card, or fewer again.
    ExpandText(Uuid, bool),
    /// Open a text file large.
    OpenText(Box<Attachment>),
    /// Show the app in the theme of a file, or keep that theme (GEL-224).
    TryTheme(Box<gelabber_client::Theme>),
    KeepTheme(Box<gelabber_client::Theme>),
    /// Take every link preview off this message, for good.
    RemovePreviews(Uuid),
}

impl MediaAction {
    pub(super) fn download(att: &Attachment) -> Self {
        Self::Download {
            url: download_url(att.id),
            name: att.filename.clone(),
        }
    }

    /// As asked for in `message`, which the viewer's bar is about.
    pub fn of(self, message: &Message) -> Self {
        let at = message.created_at;
        self.sent(Sender::new(
            message.channel_id,
            message.id,
            &message.author,
            at,
        ))
    }

    /// [`Self::of`] where only the message's sender is known.
    pub(super) fn sent(mut self, from: Sender) -> Self {
        if let Self::Open(view) = &mut self {
            view.from = Some(from);
        }
        self
    }
}

/// A right click on the file drawn in `rect`, also on what lies over it; one
/// still on its way up has nothing to copy or save.
pub(super) fn file_menu(ui: &Ui, rect: Rect, att: &Attachment) -> Option<MediaAction> {
    (!att.id.is_nil()
        && ui.input(|i| i.pointer.secondary_clicked())
        && ui.rect_contains_pointer(rect))
    .then(|| MediaAction::Menu(Box::new(att.clone())))
}

/// Who sent the pictures of the viewer, when, and with which message.
#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub channel: Uuid,
    pub message: Uuid,
    pub author: Uuid,
    pub name: String,
    pub kind: AuthorKind,
    pub avatar: Option<String>,
    pub at: Timestamp,
}

impl Sender {
    pub(super) fn new(channel: Uuid, message: Uuid, author: &Author, at: Timestamp) -> Self {
        Self {
            channel,
            message,
            author: author.id,
            name: author.shown_name().to_owned(),
            kind: author.kind(),
            avatar: author.avatar_url.clone(),
            at,
        }
    }
}

/// A picture the lightbox shows: the original, the 800 thumbnail to show
/// while it loads, the name it is saved under, and its size in pixels as
/// the server measured it (upright), which stays the same through the
/// thumbnail → original swap.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub url: String,
    pub preview: Option<String>,
    pub name: String,
    pub size: Option<Vec2>,
    /// The uploader's alt text (#575), shown under the picture.
    pub alt: Option<String>,
}

impl Picture {
    /// Whether it is a file of a message, whose address can be copied and
    /// which is served as a download; a preview's picture is neither.
    fn is_attachment(&self) -> bool {
        self.url.starts_with("/api/attachments/")
    }
}

/// The lightbox (components/ImageLightbox.tsx): the pictures it steps
/// through, the one shown, and how far it is zoomed in (1 = fitted).
#[derive(Clone, Debug, PartialEq)]
pub struct Lightbox {
    pub items: Vec<Picture>,
    pub index: usize,
    pub zoom: f32,
    /// The picture's centre moved away from the stage's, in points.
    pub pan: Vec2,
    /// The message it was opened in; none outside messages.
    pub from: Option<Sender>,
    /// How large its pictures are decoded.
    fit: Fit,
}

impl Lightbox {
    pub fn new(items: Vec<Picture>, index: usize) -> Self {
        let index = index.min(items.len().saturating_sub(1));
        Self {
            items,
            index,
            zoom: 1.0,
            pan: Vec2::ZERO,
            from: None,
            fit: Fit::Full,
        }
    }

    /// An avatar's animation, at the size every avatar plays at.
    pub fn animated_avatar(url: String, name: String) -> Self {
        Self {
            fit: Fit::Avatar,
            ..Self::single(url, name)
        }
    }

    /// One picture, such as a link preview's.
    pub fn single(url: String, name: String) -> Self {
        Self::new(
            vec![Picture {
                url,
                preview: None,
                name,
                size: None,
                alt: None,
            }],
            0,
        )
    }

    pub fn current(&self) -> Option<&Picture> {
        self.items.get(self.index)
    }

    /// Steps by `by`, wrapping around, and fits the next picture.
    pub fn step(&mut self, by: isize) {
        let n = self.items.len() as isize;
        if n > 1 {
            self.index = (self.index as isize + by).rem_euclid(n) as usize;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }
}

type DownloadErrors = Arc<Mutex<Vec<String>>>;

fn download_errors(ctx: &egui::Context) -> DownloadErrors {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<DownloadErrors>(egui::Id::unique("gelabber-download-errors"))
            .clone()
    })
}

/// Fetches `url` with the app's session (a browser would have none) and
/// asks where to save it, suggesting `name`; a failed fetch is a toast.
pub fn download(ctx: &egui::Context, client: &gelabber_client::Client, url: &str, name: &str) {
    let ctx = ctx.clone();
    let http = client.http().clone();
    let (url, name) = (url.to_owned(), safe_file_name(name));
    client.spawn(async move {
        match http.bytes(&url, gelabber_client::Download::File).await {
            Ok(bytes) => {
                crate::platform::files::save(&ctx, texts::attachment_save_title(), &name, bytes)
            }
            Err(e) => {
                tracing::warn!("download {url}: {e}");
                // A lost session sends the app to the login page instead.
                if let Some(text) = crate::toasts::error_text(&e) {
                    download_errors(&ctx)
                        .lock()
                        .push(texts::attachment_download_failed(&text));
                }
                ctx.request_repaint();
            }
        }
    });
}

/// Downloads that failed since the last call, for the toasts.
pub fn take_download_errors(ctx: &egui::Context) -> Vec<String> {
    std::mem::take(&mut *download_errors(ctx).lock())
}

/// Kinds of video and of audio files the system's programs open (GEL-271).
const VIDEO_KINDS: &[&str] = &[
    "mp4", "m4v", "mov", "webm", "mkv", "avi", "ogv", "mpg", "mpeg", "wmv", "3gp",
];
const AUDIO_KINDS: &[&str] = &[
    "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "weba", "mka", "aif", "aiff", "wma",
];

/// Whether the name `att` is saved under ends in one of `kinds`: the
/// system opens the saved file by that name, and cleaning it can drop the
/// extension the server's name has ("..mp4" is saved as "mp4").
fn named_as(att: &Attachment, kinds: &[&str]) -> bool {
    std::path::Path::new(&safe_file_name(&att.filename))
        .extension()
        .is_some_and(|kind| kinds.contains(&kind.to_string_lossy().to_ascii_lowercase().as_str()))
}

/// A video by its content type and its name both.
pub(super) fn is_video(att: &Attachment) -> bool {
    att.content_type.starts_with("video/") && named_as(att, VIDEO_KINDS)
}

/// Whether the row of `att` offers "Öffnen" (GEL-271): a video, or audio
/// the player here cannot play, by its content type and its name both.
/// Any other file stays a plain download.
fn opens_outside(call: &Call, att: &Attachment) -> bool {
    let audio = att.content_type.starts_with("audio/") && named_as(att, AUDIO_KINDS);
    !att.id.is_nil() && (is_video(att) || audio && !player::plays(call, att))
}

/// How far the file `id` is that "Öffnen" fetches; none when it is not.
fn opening(ctx: &egui::Context, id: Uuid) -> Option<Progress> {
    shown(ctx).lock().opening.get(&id).copied()
}

/// "Öffnen" (GEL-271): fetches the attachment into the media cache, its
/// progress on its row, then opens it in the system's program for it; a
/// failed fetch is a toast. A click while it loads does nothing.
pub fn open_outside(ctx: &egui::Context, client: &gelabber_client::Client, id: Uuid, name: &str) {
    use crate::platform::files::{Notice, notice};
    let shown = shown(ctx);
    if shown
        .lock()
        .opening
        .insert(id, Progress::default())
        .is_some()
    {
        return;
    }
    ctx.request_repaint();
    let (ctx, name) = (ctx.clone(), name.to_owned());
    let (media, http) = (client.media().clone(), client.http().clone());
    client.spawn(async move {
        let mut percent = None;
        let progress = |now: Progress| {
            shown.lock().opening.insert(id, now);
            // A frame per percent, not per piece.
            if now.percent() != percent {
                percent = now.percent();
                ctx.request_repaint();
            }
        };
        let fetched = media.fetch(&http, id, &name, progress).await;
        shown.lock().opening.remove(&id);
        let error = match fetched {
            Ok(path) => return notice(&ctx, Notice::Open(path)),
            // A sign-out meanwhile: nothing to open.
            Err(FetchError::Cleared) => return ctx.request_repaint(),
            Err(FetchError::Download(error)) => error,
        };
        tracing::warn!("open {id}: {error}");
        // A lost session sends the app to the login page instead.
        let text = match &error {
            DownloadError::Api(e) => crate::toasts::error_text(e),
            DownloadError::File(e) => Some(e.clone()),
        };
        match text {
            Some(text) => notice(
                &ctx,
                Notice::Failed(texts::attachment_download_failed(&text)),
            ),
            None => ctx.request_repaint(),
        }
    });
}

/// What the attachments remember between frames: when a download link was
/// last pressed, and what plays.
#[derive(Default)]
struct Shown {
    started: HashMap<Uuid, f64>,
    /// GIF messages the reader started or stopped (`chosen`).
    gifs: HashMap<Uuid, bool>,
    /// Animated preview pictures the reader started or stopped (GEL-159).
    pictures: HashMap<egui::Id, bool>,
    /// The spoilers the reader opened in this view (`spoiler_id`, GEL-112),
    /// and since when their picture is there.
    revealed: HashMap<egui::Id, Option<f64>>,
    /// Files being fetched to open in another program, and how far
    /// (GEL-271).
    opening: HashMap<Uuid, Progress>,
}

fn shown(ctx: &egui::Context) -> Arc<Mutex<Shown>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::unique("gelabber-attachments"), || {
            Arc::new(Mutex::new(Shown::default()))
        })
        .clone()
    })
}

fn spoiler_id(file: Uuid) -> egui::Id {
    egui::Id::unique(("spoiler", file))
}

fn preview_id(message: Uuid, url: &str) -> egui::Id {
    egui::Id::unique(("spoiler-preview", message, url))
}

fn hidden(ctx: &egui::Context, id: egui::Id) -> bool {
    !shown(ctx).lock().revealed.contains_key(&id)
}

/// Whether `att` is a spoiler that still needs its click.
pub(super) fn covered(ctx: &egui::Context, att: &Attachment, spoilers_shown: bool) -> bool {
    att.spoiler && !spoilers_shown && hidden(ctx, spoiler_id(att.id))
}

/// [`covered`] of the card of a link in `message`.
pub(super) fn preview_covered(
    ctx: &egui::Context,
    message: Uuid,
    preview: &LinkPreview,
    spoilers_shown: bool,
) -> bool {
    preview.spoiler && !spoilers_shown && link_covered(ctx, message, &preview.url)
}

/// Whether the spoiler link to `url` in `message`, or its card, still needs
/// its click.
pub(super) fn link_covered(ctx: &egui::Context, message: Uuid, url: &str) -> bool {
    hidden(ctx, preview_id(message, url))
}

fn reveal(ctx: &egui::Context, ids: impl IntoIterator<Item = egui::Id>) {
    let ids = ids.into_iter().map(|id| (id, None));
    shown(ctx).lock().revealed.extend(ids);
    ctx.request_repaint();
}

/// A conversation opened afresh covers its spoilers again.
pub(super) fn cover_again(ctx: &egui::Context) {
    shown(ctx).lock().revealed.clear();
}

/// `useDownload`: whether the link of `id` says "Download gestartet".
pub(super) fn download_started(ctx: &egui::Context, id: Uuid) -> bool {
    let now = ctx.input(|i| i.time);
    let at = shown(ctx).lock().started.get(&id).copied();
    match at {
        Some(at) if now - at < DOWNLOAD_STARTED => {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                DOWNLOAD_STARTED - (now - at),
            ));
            true
        }
        _ => false,
    }
}

/// A press on a download link: it starts once, then rests for 4s.
pub(super) fn start_download(ctx: &egui::Context, id: Uuid) -> bool {
    if download_started(ctx, id) {
        return false;
    }
    let now = ctx.input(|i| i.time);
    shown(ctx).lock().started.insert(id, now);
    true
}

enum Piece {
    /// A single picture: its box (border included).
    Image {
        att: Attachment,
        url: String,
        size: Vec2,
        /// Beyond 1:3 the picture fills its box and is cut.
        cropped: bool,
        upload: Option<UploadState>,
        gallery: Vec<Picture>,
    },
    /// Several pictures as a mosaic by count; the last tile says how many
    /// more there are.
    Grid {
        cells: Vec<Cell>,
        more: usize,
        gallery: Vec<Picture>,
    },
    /// A picture that did not load (`AttachmentImageFailed`).
    Failed {
        att: Attachment,
        size: Vec2,
    },
    /// A single picture that is a spoiler, in its box.
    CoveredPicture {
        att: Attachment,
        size: Vec2,
        upload: Option<UploadState>,
    },
    CoveredFile(CoveredFile),
    File(Box<FilePiece>),
    Voice(Box<VoiceRow>),
    Video(Box<VideoRow>),
    Text(Box<TextCard>),
    Theme(Box<ThemeCard>),
}

impl Piece {
    fn width(&self) -> f32 {
        match self {
            Self::Image { size, .. }
            | Self::Failed { size, .. }
            | Self::CoveredPicture { size, .. } => size.x,
            Self::Grid { cells, .. } => cells.iter().map(|c| c.rect.right()).fold(0.0, f32::max),
            Self::CoveredFile(file) => file.size.x,
            Self::File(file) => file.width,
            Self::Voice(row) => row.width(),
            Self::Video(row) => row.width(),
            Self::Text(card) => card.size().x,
            Self::Theme(card) => card.size().x,
        }
    }
}

struct Cell {
    att: Attachment,
    url: String,
    /// Relative to the mosaic's top left corner.
    rect: Rect,
    upload: Option<UploadState>,
    /// The spoilers a click on it reveals; it is covered while there are
    /// any. The last tile also stands for the pictures past it.
    covers: Vec<Uuid>,
}

/// The row of a spoiler not yet revealed: nothing of the file.
struct CoveredFile {
    id: Uuid,
    label: Block,
    upload: Option<Upload>,
    size: Vec2,
}

struct FilePiece {
    att: Attachment,
    name: Block,
    size: Block,
    upload: Option<Upload>,
    started: bool,
    width: f32,
    /// The link's name: what it shows.
    label: String,
    /// Plays it; the name is the download.
    player: Option<FilePlayer>,
    /// "Öffnen" beside the download ([`opens_outside`]).
    opens: bool,
    /// Under the name of a video that does not play here: that it does
    /// not.
    note: Option<Block>,
}

/// Laid-out attachments: pieces at y offsets inside a column.
pub struct Media {
    pieces: Vec<(f32, Piece)>,
    pub height: f32,
    /// My sent message: its pictures' alt texts can be changed (#575).
    editable: Option<Uuid>,
}

/// A search hit's single picture and its mosaic, at most.
const SMALL_BOX: f32 = 160.0;
const SMALL_GRID: f32 = 200.0;

/// The box of a single picture (`imageFit`, the 1px border inside it)
/// and whether it is cropped: the server's size, else the one measured.
pub fn image_box(known: Option<Vec2>, width: f32) -> (Vec2, bool) {
    match known {
        Some(n) if n.x > 0.0 && n.y > 0.0 => pictures::fit(n, width),
        _ => (vec2(PICTURE_BOX.min(width), UNKNOWN_BOX_HEIGHT), false),
    }
}

/// A message's pictures as the lightbox steps through them.
fn gallery(pictures: &[&Attachment]) -> Vec<Picture> {
    pictures
        .iter()
        .filter(|a| !a.id.is_nil())
        .map(|a| Picture {
            url: attachment_url(a.id),
            preview: pictures::preview_url(a),
            name: a.filename.clone(),
            size: pictures::known_size(a),
            alt: a.description.clone(),
        })
        .collect()
}

/// Where `att` is in its message's gallery.
fn gallery_index(gallery: &[Picture], att: &Attachment) -> usize {
    let url = attachment_url(att.id);
    gallery.iter().position(|s| s.url == url).unwrap_or(0)
}

fn natural(ui: &Ui, images: &Images, url: &str) -> Option<Vec2> {
    images.natural(ui.ctx(), url, Fit::Inline)
}

/// How large a picture drawn `width` wide is decoded.
fn decoded(width: f32) -> Fit {
    if width > INLINE[0] {
        Fit::Full
    } else {
        Fit::Inline
    }
}

/// A picture that failed, not one still on its way up (`isPendingId`).
pub(super) fn failed(ui: &Ui, images: &Images, att: &Attachment, url: &str, width: f32) -> bool {
    !att.id.is_nil() && images.failed(ui.ctx(), url, decoded(width))
}

/// What the files' message and its reader add to them.
#[derive(Clone, Copy, Default)]
pub struct Around<'a> {
    /// The files' states while my message is on its way.
    pub uploads: Option<&'a [UploadState]>,
    /// My sent message: its pictures' alt texts can be changed (#575).
    pub editable: Option<Uuid>,
    /// Spoilers need no click (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
    /// A search hit's files: small pictures, and every other file as a row
    /// (`SmallAttachments`, GEL-141).
    pub small: bool,
    /// A single file as large as the column is wide and this is high.
    pub high: Option<f32>,
}

/// One picture of a message as a tile `size` large; the viewer steps through
/// all of the message's `pictures`.
pub(super) fn tile(
    ui: &Ui,
    att: &Attachment,
    pictures: &[&Attachment],
    size: Vec2,
    spoilers_shown: bool,
) -> Media {
    let covered = |a: &Attachment| covered(ui.ctx(), a, spoilers_shown);
    let open: Vec<&Attachment> = pictures.iter().copied().filter(|a| !covered(a)).collect();
    let cell = Cell {
        att: att.clone(),
        url: pictures::inline_url(att, size, ui.ctx().pixels_per_point()),
        rect: Rect::from_min_size(Pos2::ZERO, size),
        upload: None,
        covers: covered(att).then_some(att.id).into_iter().collect(),
    };
    let grid = Piece::Grid {
        cells: vec![cell],
        more: 0,
        gallery: gallery(&open),
    };
    Media {
        pieces: vec![(0.0, grid)],
        height: size.y,
        editable: None,
    }
}

/// The file `att` as large as `room`, and how wide that is; a picture opens
/// with the others `among` its message's files.
pub(super) fn large(
    ui: &Ui,
    images: &Images,
    call: &Call,
    (att, among): (&Attachment, &[Attachment]),
    room: Vec2,
    around: Around,
) -> Option<(Media, f32)> {
    let around = Around {
        high: Some(room.y),
        ..around
    };
    let mut media = layout(ui, images, call, std::slice::from_ref(att), room.x, around)?;
    let (_, piece) = media.pieces.first_mut()?;
    if let Piece::Image { gallery: open, .. } = piece {
        let pictures: Vec<&Attachment> = among
            .iter()
            .filter(|a| is_image(&a.content_type))
            .filter(|a| !covered(ui.ctx(), a, around.spoilers_shown))
            .collect();
        *open = gallery(&pictures);
    }
    let width = piece.width();
    Some((media, width))
}

/// Lays out `attachments` in a column `width` wide.
pub fn layout(
    ui: &Ui,
    images: &Images,
    call: &Call,
    attachments: &[Attachment],
    width: f32,
    around: Around,
) -> Option<Media> {
    if attachments.is_empty() {
        return None;
    }
    let Around {
        uploads,
        editable,
        spoilers_shown,
        small,
        high,
    } = around;
    let covered = |a: &Attachment| covered(ui.ctx(), a, spoilers_shown);
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let upload_of = |a: &Attachment| {
        let i = attachments.iter().position(|x| std::ptr::eq(x, a))?;
        uploads.and_then(|u| u.get(i).copied())
    };
    let pictures: Vec<&Attachment> = attachments
        .iter()
        .filter(|a| is_image(&a.content_type))
        .collect();
    let mut pieces = Vec::new();
    let mut y = 0.0;
    let mut push = |pieces: &mut Vec<(f32, Piece)>, h: f32, piece: Piece| {
        if !pieces.is_empty() {
            y += 6.0;
        }
        pieces.push((y, piece));
        y += h;
    };
    let ppp = ui.ctx().pixels_per_point();
    let image_box = |known: Option<Vec2>| {
        if let Some(high) = high {
            let size = known.unwrap_or(vec2(PICTURE_BOX, UNKNOWN_BOX_HEIGHT));
            return (pictures::fit_large(size, vec2(width, high)), false);
        }
        let (size, cropped) = image_box(known, width);
        let most = if small { SMALL_BOX } else { f32::INFINITY };
        (size * 1f32.min(most / size.max_elem()), cropped)
    };
    let open: Vec<&Attachment> = pictures.iter().copied().filter(|a| !covered(a)).collect();
    if pictures.len() == 1 && open.is_empty() {
        let a = pictures[0];
        let (size, _) = image_box(pictures::known_size(a));
        let upload = upload_of(a);
        let att = a.clone();
        push(
            &mut pieces,
            size.y,
            Piece::CoveredPicture { att, size, upload },
        );
    } else if pictures.len() == 1 {
        let a = pictures[0];
        let known = pictures::known_size(a);
        let (shape, _) = image_box(known);
        let url = pictures::inline_url(a, shape, ppp);
        if failed(ui, images, a, &url, shape.x) {
            // The box the picture would have had.
            let (size, _) = image_box(known);
            push(
                &mut pieces,
                size.y,
                Piece::Failed {
                    att: a.clone(),
                    size,
                },
            );
        } else {
            let known = known.or_else(|| natural(ui, images, &url));
            let (size, cropped) = image_box(known);
            push(
                &mut pieces,
                size.y,
                Piece::Image {
                    att: a.clone(),
                    url,
                    size,
                    cropped,
                    upload: upload_of(a),
                    gallery: gallery(&open),
                },
            );
        }
    } else if pictures.len() > 1 {
        let most = if small { SMALL_GRID } else { f32::INFINITY };
        let (size, rects) = pictures::tiles(pictures.len(), width.min(most));
        let more = pictures.len() - rects.len();
        let cells = pictures
            .iter()
            .enumerate()
            .zip(rects)
            .map(|((i, a), rect)| {
                let last = more > 0 && i + more + 1 == pictures.len();
                let behind = if last {
                    &pictures[i..]
                } else {
                    &pictures[i..=i]
                };
                let covers = behind.iter().filter(|a| covered(a)).map(|a| a.id);
                Cell {
                    att: (*a).clone(),
                    url: pictures::inline_url(a, rect.size(), ppp),
                    rect,
                    upload: upload_of(a),
                    covers: covers.collect(),
                }
            })
            .collect();
        push(
            &mut pieces,
            size.y,
            Piece::Grid {
                cells,
                more,
                gallery: gallery(&open),
            },
        );
    }
    for a in attachments.iter().filter(|a| !is_image(&a.content_type)) {
        let upload = match (upload_of(a), opening(ui.ctx(), a.id)) {
            (Some(state), _) => Upload::layout(ui, state, c.muted),
            (None, Some(progress)) => Some(Upload::loading(ui, progress, c.muted)),
            (None, None) => None,
        };
        if covered(a) {
            let row = CoveredFile::layout(ui, a.id, upload);
            push(&mut pieces, row.size.y, Piece::CoveredFile(row));
            continue;
        }
        if let Some(voice) = &a.voice
            && !small
            && player::plays(call, a)
        {
            let row = VoiceRow::layout(ui, call, a, voice, upload, width);
            push(
                &mut pieces,
                player::VOICE_HEIGHT,
                Piece::Voice(Box::new(row)),
            );
            continue;
        }
        if !small && video_player::plays(ui.ctx(), call, a) {
            let row = VideoRow::layout(ui, call, a, width, high);
            push(&mut pieces, row.height(), Piece::Video(Box::new(row)));
            continue;
        }
        if !small && let Some(card) = ThemeCard::layout(ui, images, a, width) {
            push(&mut pieces, card.size().y, Piece::Theme(Box::new(card)));
            continue;
        }
        if !small && text_file::previews(a) {
            let card = TextCard::layout(ui, images, a, width);
            push(&mut pieces, card.size().y, Piece::Text(Box::new(card)));
            continue;
        }
        let started = download_started(ui.ctx(), a.id);
        // With an upload state last, the size is a plain 13px span.
        let size = if started {
            Block::single(
                ui,
                texts::attachment_download_started(),
                SIZE_STYLE,
                c.muted,
            )
        } else if upload.is_some() {
            Block::single(ui, &format_size(a.size), FILE_STYLE.weight(400.0), c.text)
        } else {
            Block::single(ui, &format_size(a.size), SIZE_STYLE, c.muted)
        };
        let upload_w = upload.as_ref().map_or(0.0, |u| 8.0 + u.room);
        let player = FilePlayer::of(call, a).filter(|_| !small);
        // The button in the paperclip's place, and the download's arrow.
        let player_w = if player.is_some() {
            PLAYER_INDENT + 8.0 + 15.0
        } else {
            0.0
        };
        let opens = player.is_none() && opens_outside(call, a);
        let open_w = if opens {
            12.0 + Block::single(ui, texts::attachment_open(), STATE_STYLE, c.accent_text).width()
        } else {
            0.0
        };
        let around =
            10.0 + 15.0 + 8.0 + 8.0 + size.width() + upload_w + player_w + open_w + 12.0 + 2.0;
        let file_name = a.shown_name();
        // The whole name, its extension too: a file can be a program
        // (GEL-305).
        let name = Block::wrapped(
            ui,
            &file_name,
            FILE_STYLE,
            c.text,
            (width - around).max(FILE_STYLE.size),
        );
        let least = if player.is_some() {
            player::FILE_WIDTH
        } else {
            0.0
        };
        // A media core that is missing on this build is no news per video.
        let unplayable = video_player::unplayable(ui.ctx(), call, a.id)
            .filter(|why| is_video(a) && *why != gelabber_call::Unplayable::NoMediaCore);
        let note = unplayable.map(|_| {
            Block::wrapped(
                ui,
                texts::video_unplayable(),
                SIZE_STYLE,
                c.muted,
                (width - 10.0 - 15.0 - 8.0 - 12.0).max(SIZE_STYLE.size),
            )
        });
        let note_w = note
            .as_ref()
            .map_or(0.0, |n| 10.0 + 15.0 + 8.0 + n.width() + 12.0);
        let w = (around + name.width()).max(least).max(note_w).min(width);
        push(
            &mut pieces,
            FILE_PAD
                + name.height()
                + player.as_ref().map_or(0.0, FilePlayer::extra_height)
                + note.as_ref().map_or(0.0, Block::height),
            Piece::File(Box::new(FilePiece {
                att: a.clone(),
                name,
                size,
                upload,
                started,
                width: w,
                label: format!(
                    "{} {}",
                    file_name,
                    if started {
                        texts::attachment_download_started().to_owned()
                    } else {
                        format_size(a.size)
                    }
                ),
                player,
                opens,
                note,
            })),
        );
    }
    Some(Media {
        pieces,
        height: y,
        editable,
    })
}

pub(super) fn paint_image(
    ui: &Ui,
    images: &Images,
    att: &Attachment,
    url: &str,
    (rect, radius): (Rect, f32),
    cover: bool,
    play: bool,
) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let fit = decoded(rect.width());
    let mut state = images.frame(ui.ctx(), url, play, fit);
    // A fresh picture switches to its thumbnail once the server has made
    // it; the original already on screen stays until the thumbnail is in.
    let original = attachment_url(att.id);
    if !matches!(state, ImageState::Ready(_))
        && url != original
        && images.peek(&original, fit).is_some()
    {
        // Counted as drawn: on screen it must not be dropped.
        state = images.shown(ui.ctx(), &original, fit);
    }
    if !matches!(state, ImageState::Ready(_))
        && let Some(color) = pictures::placeholder(att)
    {
        // The picture's average colour until it arrives (#574).
        painter.rect_filled(rect.shrink(1.0), corner(radius - 1.0), color);
    }
    if let ImageState::Ready(texture) = state {
        let inner = rect.shrink(1.0);
        let uv = if cover {
            cover_uv(texture.resolution_vec2(), inner.size())
        } else {
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))
        };
        painter.add(
            egui::epaint::RectShape::filled(inner, corner(radius - 1.0), Color32::WHITE)
                .with_texture(texture.id(), uv),
        );
        clear_up(ui, images, att, (rect, radius));
    } else if att.spoiler && !hidden(ui.ctx(), spoiler_id(att.id)) {
        paint_blurred(ui, images, att, (rect, radius), 1.0);
    }
    painter.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(1.0, theme.c.border),
        StrokeKind::Inside,
    );
}

/// "GIF" in the corner of an animation shown as its first frame: it
/// plays in the lightbox.
fn paint_animated_badge(ui: &Ui, att: &Attachment, url: &str, rect: Rect) {
    if !att.animated || url == attachment_url(att.id) {
        return;
    }
    let block = Block::single(ui, texts::attachment_animated(), SIZE_STYLE, Color32::WHITE);
    let badge = Rect::from_min_size(
        // Bottom right, as on the web: the top left belongs to "ALT".
        pos2(
            rect.right() - 6.0 - block.width() - 8.0,
            rect.bottom() - 6.0 - block.height() - 2.0,
        ),
        vec2(block.width() + 8.0, block.height() + 2.0),
    );
    ui.painter().rect_filled(
        badge,
        corner(Theme::of(ui.ctx()).radius.xs),
        Color32::from_black_alpha(160),
    );
    block.paint(ui.painter(), pos2(badge.left() + 4.0, badge.top() + 1.0));
}

/// "Animation zu groß" at the top right of an animation shown as its
/// first frame because it is too large to play.
fn paint_capped_badge(ui: &Ui, images: &Images, url: &str, fit: Fit, rect: Rect) {
    if !images.capped(url, fit) {
        return;
    }
    let text = texts::attachment_animation_too_large();
    let block = Block::single(ui, text, SIZE_STYLE, Color32::WHITE);
    let badge = Rect::from_min_size(
        pos2(rect.right() - 6.0 - block.width() - 8.0, rect.top() + 6.0),
        vec2(block.width() + 8.0, block.height() + 2.0),
    );
    ui.painter().rect_filled(
        badge,
        corner(Theme::of(ui.ctx()).radius.xs),
        Color32::from_black_alpha(160),
    );
    block.paint(ui.painter(), pos2(badge.left() + 4.0, badge.top() + 1.0));
    status(ui, badge, text);
}

/// "ALT" at the top left of a picture with an alt text (#575): hovering
/// or focusing it shows the text below it. On my own picture a click
/// changes it, and one without shows a dashed "ALT" on hover to add one.
fn paint_alt_badge(
    ui: &Ui,
    att: &Attachment,
    rect: Rect,
    id: egui::Id,
    editable: Option<Uuid>,
    hovered: bool,
) -> Option<MediaAction> {
    let message = editable.filter(|_| !att.id.is_nil());
    let text = att.description.as_deref();
    let block = Block::single(ui, texts::alt_badge(), SIZE_STYLE, Color32::WHITE);
    let badge = Rect::from_min_size(
        rect.min + vec2(6.0, 6.0),
        vec2(block.width() + 10.0, block.height() + 2.0),
    );
    let focus_id = id.with("badge");
    if text.is_none() && message.is_none() {
        return None;
    }
    // Registered also while unseen, so Tab and AccessKit reach "add" on my
    // own picture; drawn on hover or focus.
    let response = ui.interact(badge, focus_id, Sense::click());
    response.widget_info(|| {
        // The text itself is already the picture's name.
        let label = match text {
            Some(_) => texts::alt_show().to_owned(),
            None => format!("{}: {}", texts::alt_add(), att.filename),
        };
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    if text.is_none() && !(hovered || response.hovered() || response.has_focus()) {
        return None;
    }
    let painter = ui.painter();
    if text.is_some() {
        painter.rect_filled(
            badge,
            corner(Theme::of(ui.ctx()).radius.xs),
            Color32::from_black_alpha(166),
        );
    } else {
        painter.rect_filled(
            badge,
            corner(Theme::of(ui.ctx()).radius.xs),
            Color32::from_black_alpha(115),
        );
        dashed(painter, badge, Color32::from_white_alpha(204));
    }
    block.paint(painter, pos2(badge.left() + 5.0, badge.top() + 1.0));
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, badge, 3.0, &Theme::of(ui.ctx()));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(if message.is_some() {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Default
        });
    }
    if let Some(text) = text
        && (response.hovered() || response.has_focus())
    {
        // Above the list, so a small picture does not cut it.
        let width = 320f32.min((rect.width() - 12.0).max(160.0));
        let body = Block::wrapped(
            ui,
            text,
            crate::text::UI.weight(400.0),
            Color32::WHITE,
            width,
        );
        let bubble = Rect::from_min_size(
            pos2(badge.left(), badge.bottom() + 4.0),
            body.size() + vec2(16.0, 12.0),
        );
        let layer = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("bubble")));
        layer.rect_filled(
            bubble,
            corner(Theme::of(ui.ctx()).radius.xs),
            Color32::from_black_alpha(217),
        );
        body.paint(&layer, bubble.min + vec2(8.0, 6.0));
    }
    let message = message?;
    response.clicked().then(|| MediaAction::EditAlt {
        message,
        attachment: att.id,
        name: att.filename.clone(),
        text: att.description.clone(),
    })
}

/// "+N" over the last tile of a mosaic (`.lr-attachment-more`).
fn paint_more(ui: &Ui, rect: Rect, hidden: usize) {
    let painter = ui.painter();
    painter.rect_filled(
        rect.shrink(1.0),
        CornerRadius::same(6),
        Color32::from_black_alpha(140),
    );
    let text = Block::single(ui, &format!("+{hidden}"), crate::text::PAGE, Color32::WHITE);
    text.paint(painter, rect.center() - text.size() / 2.0);
}

/// "+N" in the top right corner of a tile that failed to load or is covered,
/// so the pictures past it are still announced and seen.
fn paint_more_corner(ui: &Ui, rect: Rect, hidden: usize, id: egui::Id) {
    let text = Block::single(
        ui,
        &format!("+{hidden}"),
        crate::text::UI.weight(600.0),
        Color32::WHITE,
    );
    let pill = Rect::from_min_size(
        pos2(rect.right() - 6.0 - text.width() - 12.0, rect.top() + 6.0),
        text.size() + vec2(12.0, 4.0),
    );
    ui.painter()
        .rect_filled(pill, CornerRadius::same(4), Color32::from_black_alpha(160));
    text.paint(ui.painter(), pill.center() - text.size() / 2.0);
    ui.interact(pill, id, Sense::hover()).widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, texts::attachment_more(hidden))
    });
}

/// The button over a spoiler (`SpoilerCover.tsx`, GEL-112): whether it was
/// pressed.
fn cover_button(ui: &Ui, rect: Rect, id: egui::Id) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = texts::content_show_spoiler_label();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    picture_ring(ui, &response, rect);
    response.clicked()
}

/// How long a revealed picture takes to be sharp.
const CLEARS_UP: f32 = 0.2;

/// The picture `att` out of focus and darkened, `alpha` of it: a plain area
/// while it is not there.
fn paint_blurred(
    ui: &Ui,
    images: &Images,
    att: &Attachment,
    (rect, radius): (Rect, f32),
    alpha: f32,
) {
    let c = Theme::of(ui.ctx()).c;
    let painter = ui.painter();
    let texture = (!att.id.is_nil() && is_image(&att.content_type)).then(|| {
        let url = pictures::still_url(att, Vec2::ZERO, 1.0);
        let state = images.shown(ui.ctx(), &url, Fit::Blurred);
        state.texture().cloned()
    });
    let Some(texture) = texture.flatten() else {
        let plain = mix(c.bg, c.text, 0.22).gamma_multiply(alpha);
        painter.rect_filled(rect, corner(radius), plain);
        return;
    };
    let uv = cover_uv(texture.resolution_vec2(), rect.size());
    let white = Color32::WHITE.gamma_multiply(alpha);
    painter.add(
        egui::epaint::RectShape::filled(rect, corner(radius), white).with_texture(texture.id(), uv),
    );
    let veil = Color32::from_black_alpha(90).gamma_multiply(alpha);
    painter.rect_filled(rect, corner(radius), veil);
}

/// The blur going off a picture the reader just revealed.
fn clear_up(ui: &Ui, images: &Images, att: &Attachment, place: (Rect, f32)) {
    if !att.spoiler {
        return;
    }
    let now = ui.input(|i| i.time);
    let since = {
        let shown = shown(ui.ctx());
        let mut shown = shown.lock();
        let Some(since) = shown.revealed.get_mut(&spoiler_id(att.id)) else {
            return;
        };
        *since.get_or_insert(now)
    };
    let time = crate::theme::motion::time(ui.ctx(), CLEARS_UP);
    let gone = (now - since) as f32;
    if gone < time {
        let left = 1.0 - crate::widgets::motion::ease_out(gone / time);
        paint_blurred(ui, images, att, place, left);
        ui.ctx().request_repaint();
    }
}

/// The spoiler `att` in a picture's place: out of focus, under `label`.
pub fn paint_spoiler(ui: &Ui, images: &Images, att: &Attachment, place: (Rect, f32), label: &str) {
    paint_blurred(ui, images, att, place, 1.0);
    let rect = place.0;
    let label = Block::single(ui, label, SPOILER_STYLE, Color32::WHITE);
    let pill = Rect::from_center_size(rect.center(), label.size() + vec2(20.0, 8.0));
    if pill.width() > rect.width() - 8.0 {
        icons::paint_centered(ui.painter(), Icon::EyeOff, rect, 18.0, Color32::WHITE);
        return;
    }
    ui.painter().rect_filled(
        pill,
        corner(pill.height() / 2.0),
        Color32::from_black_alpha(150),
    );
    label.paint(ui.painter(), pill.center() - label.size() / 2.0);
}

/// [`paint_spoiler`] whose press reveals `files`. A file still on its way up
/// has no id yet and stays covered.
pub(super) fn paint_cover(
    ui: &Ui,
    images: &Images,
    att: &Attachment,
    rect: Rect,
    id: egui::Id,
    files: &[Uuid],
) {
    let label = texts::content_show_spoiler_label();
    paint_spoiler(ui, images, att, (rect, RADIUS), label);
    if cover_button(ui, rect, id) {
        let sent = files.iter().filter(|file| !file.is_nil());
        reveal(ui.ctx(), sent.map(|file| spoiler_id(*file)));
    }
}

impl CoveredFile {
    fn layout(ui: &Ui, id: Uuid, upload: Option<Upload>) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let label = Block::single(ui, texts::attachment_spoiler(), SPOILER_STYLE, c.text);
        let upload_w = upload.as_ref().map_or(0.0, |u| 8.0 + u.room);
        let width = 11.0 + 15.0 + 8.0 + label.width() + upload_w + 13.0;
        Self {
            id,
            size: vec2(width, FILE_H),
            label,
            upload,
        }
    }

    fn paint(&self, ui: &Ui, at: Pos2, id: egui::Id) {
        let rect = paint_covered_row(ui, &self.label, self.size, at);
        if let Some(upload) = &self.upload {
            let x = rect.left() + 11.0 + 15.0 + 8.0 + self.label.width() + 8.0;
            upload.paint(ui, pos2(x, rect.center().y - upload.height() / 2.0), rect);
        }
        if cover_button(ui, rect, id) && !self.id.is_nil() {
            reveal(ui.ctx(), [spoiler_id(self.id)]);
        }
    }
}

/// A file's row that says only "Spoiler".
fn paint_covered_row(ui: &Ui, label: &Block, size: Vec2, at: Pos2) -> Rect {
    let c = Theme::of(ui.ctx()).c;
    let rect = Rect::from_min_size(at, size);
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter().rect(
        rect,
        corner(Theme::of(ui.ctx()).radius.lg),
        if hovered { c.hover } else { c.panel },
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let mid = rect.center().y;
    icons::paint(
        ui.painter(),
        Icon::Paperclip,
        pos2(rect.left() + 11.0, mid - 7.5),
        15.0,
        c.accent_text,
    );
    let x = rect.left() + 11.0 + 15.0 + 8.0;
    label.paint(ui.painter(), pos2(x, mid - label.height() / 2.0));
    rect
}

/// A spoiler link's row, [`FILE_H`] tall: its press reveals the link.
pub(super) fn paint_covered_link(ui: &Ui, at: Pos2, message: Uuid, url: &str) {
    let row = CoveredFile::layout(ui, Uuid::nil(), None);
    let rect = paint_covered_row(ui, &row.label, row.size, at);
    let id = preview_id(message, url);
    if cover_button(ui, rect, id) {
        reveal(ui.ctx(), [id]);
    }
}

/// The global `:focus-visible` ring around a picture link, for example
/// once the lightbox it opened hands focus back: square, as the link box
/// has no radius of its own.
fn picture_ring(ui: &Ui, response: &egui::Response, rect: Rect) {
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter();
        painter.rect_stroke(
            rect.expand(1.0),
            0.0,
            Stroke::new(2.0, theme.c.bg),
            StrokeKind::Middle,
        );
        painter.rect_stroke(
            rect.expand(3.0),
            0.0,
            Stroke::new(2.0, theme.c.focus),
            StrokeKind::Middle,
        );
    }
}

/// Whether animated pictures play on their own; else they show a still that
/// the reader starts (GEL-244).
fn animate(ui: &Ui) -> bool {
    crate::theme::motion::autoplay(ui.ctx())
}

/// Whether an animated picture plays: the reader's choice, else on its own
/// or while the pointer or the keyboard's focus is on it.
fn picture_plays(chosen: Option<bool>, autoplay: bool, pointed: bool) -> bool {
    chosen.unwrap_or(autoplay || pointed)
}

fn keyboard_focused(ui: &Ui, id: egui::Id) -> bool {
    ui.memory(|m| m.has_focus(id)) && crate::widgets::keyboard_focus(ui.ctx())
}

/// An uploaded animation where nothing plays on its own: a still with a
/// button that starts and stops it (`.lr-attachment-play`), as a click on
/// the picture opens it large.
struct Startable {
    /// The picture's own widget.
    picture: egui::Id,
    playing: bool,
}

impl Startable {
    fn new(
        ui: &Ui,
        images: &Images,
        att: &Attachment,
        url: &str,
        rect: Rect,
        picture: egui::Id,
    ) -> Option<Self> {
        let inline = att.animated && url == attachment_url(att.id);
        if animate(ui) || !inline || images.capped(url, decoded(rect.width())) {
            return None;
        }
        let chosen = shown(ui.ctx()).lock().pictures.get(&picture).copied();
        let pointed = ui.rect_contains_pointer(rect)
            || keyboard_focused(ui, picture)
            || keyboard_focused(ui, Self::button(picture));
        Some(Self {
            picture,
            playing: picture_plays(chosen, false, pointed),
        })
    }

    fn button(picture: egui::Id) -> egui::Id {
        picture.with("play")
    }

    fn paint(&self, ui: &Ui, att: &Attachment, rect: Rect) {
        const ICON: f32 = 12.0;
        let theme = Theme::of(ui.ctx());
        let word = Block::single(ui, texts::attachment_animated(), PLAY_STYLE, Color32::WHITE);
        let size = vec2(7.0 + ICON + 4.0 + word.width() + 7.0, 24.0);
        let badge = Rect::from_min_size(rect.max - Vec2::splat(6.0) - size, size);
        let response = ui.interact(badge, Self::button(self.picture), Sense::click());
        let name = att.description.as_deref().unwrap_or(&att.filename);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                self.playing,
                texts::gif_animation_label(name),
            )
        });
        let painter = ui.painter();
        painter.rect_filled(
            badge,
            corner(theme.radius.sm),
            Color32::from_black_alpha(166),
        );
        let icon = if self.playing {
            Icon::Pause
        } else {
            Icon::Play
        };
        let left = badge.left() + 7.0;
        let at = pos2(left, badge.center().y - ICON / 2.0);
        icons::paint(painter, icon, at, ICON, Color32::WHITE);
        word.paint(
            painter,
            pos2(left + ICON + 4.0, badge.center().y - word.height() / 2.0),
        );
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(painter, badge, 3.0, &theme);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            let state = shown(ui.ctx());
            state.lock().pictures.insert(self.picture, !self.playing);
        }
    }
}

/// A 1px dashed rounded box (`border: 1px dashed`), dashes 3 and gaps 3.
fn dashed(painter: &egui::Painter, rect: Rect, color: Color32) {
    let r = rect.shrink(0.5);
    let stroke = Stroke::new(1.0, color);
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let dir = (b - a).normalized();
        // Leave the rounded corners to the arcs.
        let (a, b) = (a + dir * 7.0, b - dir * 7.0);
        painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 3.0, 3.0));
    }
    for (center, start) in [
        (r.left_top() + vec2(7.0, 7.0), std::f32::consts::PI),
        (r.right_top() + vec2(-7.0, 7.0), 1.5 * std::f32::consts::PI),
        (r.right_bottom() + vec2(-7.0, -7.0), 0.0),
        (
            r.left_bottom() + vec2(7.0, -7.0),
            0.5 * std::f32::consts::PI,
        ),
    ] {
        let points: Vec<Pos2> = (0..=6)
            .map(|k| {
                let a = start + k as f32 / 6.0 * std::f32::consts::FRAC_PI_2;
                center + vec2(a.cos(), a.sin()) * 7.0
            })
            .collect();
        painter.add(egui::Shape::line(points, stroke));
    }
}

/// An underlined 12px text button in the accent text colour
/// (`.lr-attachment-image-actions > button, > a`).
pub(super) fn text_action(
    ui: &Ui,
    at: Pos2,
    label: &str,
    role: egui::Role,
    id: egui::Id,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, STATE_STYLE, c.accent_text);
    let rect = Rect::from_min_size(at, block.size());
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, label));
    block.paint(ui.painter(), rect.min);
    crate::widgets::link::underline(
        ui.painter(),
        STATE_STYLE,
        rect.top(),
        rect.left(),
        rect.right(),
        c.accent_text,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// `AttachmentImageFailed`: name, "Bild nicht geladen." (or
/// why it never shows), "Erneut laden" and "Herunterladen", centred in a
/// dashed box.
fn paint_failed(
    ui: &mut Ui,
    images: &Images,
    att: &Attachment,
    rect: Rect,
    id: egui::Id,
) -> Option<MediaAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), c.panel);
    dashed(ui.painter(), rect, c.border);
    let inner = rect.shrink(12.0 + 1.0);
    let mut name_job = crate::text::job(
        &att.filename,
        crate::text::UI.weight(400.0),
        c.text,
        Some(inner.width()),
    );
    name_job.wrap.max_rows = 1;
    let name = Block::new(ui, name_job, crate::text::UI.weight(400.0));
    let said = if images.too_large(&attachment_url(att.id), decoded(rect.width())) {
        texts::attachment_image_too_large()
    } else {
        texts::attachment_image_failed()
    };
    let status = Block::wrapped(ui, said, STATE_STYLE, c.muted, inner.width());
    let actions_h = STATE_STYLE.line_px();
    let total = 15.0 + 6.0 + name.height() + 6.0 + status.height() + 6.0 + actions_h;
    let mut y = rect.center().y - total / 2.0;
    icons::paint(
        ui.painter(),
        Icon::Paperclip,
        pos2(inner.left(), y),
        15.0,
        c.accent_text,
    );
    y += 15.0 + 6.0;
    name.paint(ui.painter(), pos2(inner.left(), y));
    y += name.height() + 6.0;
    status.paint(ui.painter(), pos2(inner.left(), y));
    self::status(
        ui,
        Rect::from_min_size(pos2(inner.left(), y), status.size()),
        said,
    );
    y += status.height() + 6.0;
    let mut action = None;
    let retry = text_action(
        ui,
        pos2(inner.left(), y),
        texts::attachment_reload(),
        egui::Role::Button,
        id.with("retry"),
    );
    if retry.clicked() {
        images.retry(&attachment_url(att.id));
        ui.ctx().request_repaint();
    }
    let download = text_action(
        ui,
        pos2(retry.rect.right() + 12.0, y),
        if download_started(ui.ctx(), att.id) {
            texts::attachment_download_started()
        } else {
            texts::attachment_download()
        },
        egui::Role::Link,
        id.with("download"),
    );
    if download.clicked() && start_download(ui.ctx(), att.id) {
        action = Some(MediaAction::download(att));
    }
    action
}

/// The upload state over a picture's bottom-left corner; the one going up
/// takes the picture's width, with its bar (`.has-progress`).
fn paint_upload_badge(ui: &Ui, rect: Rect, state: Option<UploadState>) {
    let Some((state, text)) = state.and_then(|s| Some((s, upload_text(s)?))) else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, &text, SIZE_STYLE, c.muted);
    let room = rect.width() - 12.0;
    let (width, below) = match state {
        UploadState::Uploading { .. } => (room, 5.0),
        _ => ((block.width() + 12.0).min(room), 2.0),
    };
    let size = vec2(width, 2.0 + block.height() + below);
    let badge = Rect::from_min_size(pos2(rect.left() + 6.0, rect.bottom() - 6.0 - size.y), size);
    ui.painter()
        .rect_filled(badge, corner(theme.radius.xs), c.panel.gamma_multiply(0.85));
    block.paint(
        &ui.painter().with_clip_rect(badge.intersect(ui.clip_rect())),
        pos2(badge.left() + 6.0, badge.top() + 2.0),
    );
    paint_progress(ui, badge, theme.radius.xs, share(state));
    status(ui, badge, &text);
}

/// `role="status"`: the words are read out (and found by tests).
pub(super) fn status(ui: &Ui, rect: Rect, text: &str) {
    let id = egui::Id::unique((
        "gelabber-attachment-status",
        text,
        rect.min.x as i32,
        rect.min.y as i32,
    ));
    ui.interact(rect, id, Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// Icon, name and size (and the upload state) of a file line.
pub(super) fn paint_file_line(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    name: &Block,
    size: &Block,
    upload: Option<&Upload>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 11.0, rect.center().y - 7.5),
        15.0,
        c.accent_text,
    );
    paint_file_words(ui, rect, 11.0 + 15.0 + 8.0, name, size, upload);
}

fn paint_file_words(
    ui: &Ui,
    rect: Rect,
    indent: f32,
    name: &Block,
    size: &Block,
    upload: Option<&Upload>,
) {
    let x = rect.left() + indent;
    let clip = ui
        .painter()
        .with_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect()));
    let mid = rect.center().y;
    name.paint(&clip, pos2(x, mid - name.height() / 2.0));
    let sx = x + name.width() + 8.0;
    size.paint(&clip, pos2(sx, mid - size.height() / 2.0 + 0.5));
    if let Some(upload) = upload {
        let at = pos2(sx + size.width() + 8.0, mid - upload.height() / 2.0 + 0.5);
        upload.paint(ui, at, rect);
    }
}

impl Media {
    /// Paints the attachments; a text file's shown text is selectable,
    /// added to `text`.
    pub fn paint(
        &self,
        ui: &mut Ui,
        images: &Images,
        origin: Pos2,
        id: egui::Id,
        text: &mut Option<egui::Response>,
    ) -> Option<MediaAction> {
        let autoplay = animate(ui);
        let mut action = None;
        for (n, (y, piece)) in self.pieces.iter().enumerate() {
            let top = origin.y + y;
            match piece {
                Piece::Image {
                    att,
                    url,
                    size,
                    cropped,
                    upload,
                    gallery,
                } => {
                    let rect = Rect::from_min_size(pos2(origin.x, top), *size);
                    let picture = id.with(("image", n));
                    let start = Startable::new(ui, images, att, url, rect, picture);
                    let play = start.as_ref().map_or(autoplay, |s| s.playing);
                    paint_image(ui, images, att, url, (rect, RADIUS), *cropped, play);
                    paint_animated_badge(ui, att, url, rect);
                    paint_capped_badge(ui, images, url, decoded(rect.width()), rect);
                    let hovered = ui.rect_contains_pointer(rect);
                    paint_upload_badge(ui, rect, *upload);
                    let response = ui.interact(rect, picture, Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Link,
                            true,
                            texts::attachment_enlarge_label(
                                att.description.as_deref().unwrap_or(&att.filename),
                            ),
                        )
                    });
                    picture_ring(ui, &response, rect);
                    if let Some(start) = start {
                        start.paint(ui, att, rect);
                    }
                    if let Some(a) =
                        paint_alt_badge(ui, att, rect, id.with(("alt", n)), self.editable, hovered)
                    {
                        action = Some(a);
                    }
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                    }
                    if response.clicked() && !att.id.is_nil() {
                        action = Some(MediaAction::Open(Lightbox::new(
                            gallery.clone(),
                            gallery_index(gallery, att),
                        )));
                    }
                    action = file_menu(ui, rect, att).or(action);
                }
                Piece::Failed { att, size } => {
                    let rect = Rect::from_min_size(pos2(origin.x, top), *size);
                    if let Some(a) = paint_failed(ui, images, att, rect, id.with(("failed", n))) {
                        action = Some(a);
                    }
                    action = file_menu(ui, rect, att).or(action);
                }
                Piece::CoveredPicture { att, size, upload } => {
                    let rect = Rect::from_min_size(pos2(origin.x, top), *size);
                    paint_cover(ui, images, att, rect, id.with(("image", n)), &[att.id]);
                    paint_upload_badge(ui, rect, *upload);
                }
                Piece::CoveredFile(file) => {
                    file.paint(ui, pos2(origin.x, top), id.with(("file", n)));
                }
                Piece::Grid {
                    cells,
                    more,
                    gallery,
                } => {
                    let last = cells.len().saturating_sub(1);
                    for (i, cell) in cells.iter().enumerate() {
                        let Cell {
                            att,
                            url,
                            rect,
                            upload,
                            covers,
                        } = cell;
                        let rect = rect.translate(vec2(origin.x, top));
                        let hidden = if i == last { *more } else { 0 };
                        if !covers.is_empty() {
                            let cell_id = id.with(("cell", n, i));
                            paint_cover(ui, images, att, rect, cell_id, covers);
                            if hidden > 0 {
                                paint_more_corner(ui, rect, hidden, cell_id.with("more"));
                            }
                            paint_upload_badge(ui, rect, *upload);
                            continue;
                        }
                        action = file_menu(ui, rect, att).or(action);
                        if failed(ui, images, att, url, rect.width()) {
                            let cell_id = id.with(("cell-failed", n, i));
                            if let Some(a) = paint_failed(ui, images, att, rect, cell_id) {
                                action = Some(a);
                            }
                            // The error card keeps its buttons; the count
                            // moves to a corner so it still says so.
                            if hidden > 0 {
                                paint_more_corner(ui, rect, hidden, cell_id.with("more"));
                            }
                            continue;
                        }
                        let picture = id.with(("cell", n, i));
                        // Not under a "+N", which stands for more pictures.
                        let start = (hidden == 0)
                            .then(|| Startable::new(ui, images, att, url, rect, picture))
                            .flatten();
                        let play = start.as_ref().map_or(autoplay, |s| s.playing);
                        paint_image(ui, images, att, url, (rect, RADIUS), true, play);
                        paint_animated_badge(ui, att, url, rect);
                        paint_capped_badge(ui, images, url, Fit::Inline, rect);
                        let hovered = ui.rect_contains_pointer(rect);
                        if hidden > 0 {
                            paint_more(ui, rect, hidden);
                        }
                        paint_upload_badge(ui, rect, *upload);
                        let response = ui.interact(rect, picture, Sense::click());
                        response.widget_info(|| {
                            let label = if hidden > 0 {
                                texts::attachment_more(hidden)
                            } else {
                                texts::attachment_enlarge_label(
                                    att.description.as_deref().unwrap_or(&att.filename),
                                )
                            };
                            egui::WidgetInfo::labeled(egui::Role::Link, true, label)
                        });
                        picture_ring(ui, &response, rect);
                        if let Some(start) = start {
                            start.paint(ui, att, rect);
                        }
                        if let Some(a) = paint_alt_badge(
                            ui,
                            att,
                            rect,
                            id.with(("alt", n, i)),
                            self.editable,
                            hovered,
                        ) {
                            action = Some(a);
                        }
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                        }
                        if response.clicked() && !att.id.is_nil() {
                            action = Some(MediaAction::Open(Lightbox::new(
                                gallery.clone(),
                                gallery_index(gallery, att),
                            )));
                        }
                    }
                }
                Piece::File(file) => {
                    if let Some(a) = paint_file(ui, file, pos2(origin.x, top), id.with(("file", n)))
                    {
                        action = Some(a);
                    }
                }
                Piece::Voice(row) => {
                    if let Some(a) = row.paint(ui, pos2(origin.x, top), id.with(("voice", n))) {
                        action = Some(a);
                    }
                }
                Piece::Video(row) => {
                    if let Some(a) = row.paint(ui, pos2(origin.x, top), id.with(("video", n))) {
                        action = Some(a);
                    }
                }
                Piece::Text(card) => {
                    let at = pos2(origin.x, top);
                    if let Some(a) = card.paint(ui, images, at, id.with(("text", n)), text) {
                        action = Some(a);
                    }
                    let rect = Rect::from_min_size(at, card.size());
                    action = file_menu(ui, rect, card.att()).or(action);
                }
                Piece::Theme(card) => {
                    let at = pos2(origin.x, top);
                    let rect = Rect::from_min_size(at, card.size());
                    let asked = card.paint(ui, at, id.with(("theme", n)));
                    action = file_menu(ui, rect, card.att()).or(asked).or(action);
                }
            }
        }
        action
    }
}

/// A file's row, a download; an audio file also plays in it.
fn paint_file(ui: &Ui, file: &FilePiece, at: Pos2, id: egui::Id) -> Option<MediaAction> {
    let c = Theme::of(ui.ctx()).c;
    let FilePiece {
        att,
        name,
        size,
        upload,
        started,
        width,
        label,
        player,
        opens,
        note,
    } = file;
    let line = Rect::from_min_size(at, vec2(*width, FILE_PAD + name.height()));
    let mut row = line;
    row.max.y += player.as_ref().map_or(0.0, FilePlayer::extra_height);
    row.max.y += note.as_ref().map_or(0.0, Block::height);
    let response = ui.interact(line, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, label.clone()));
    let fill = if response.hovered() { c.hover } else { c.panel };
    ui.painter().rect(
        row,
        corner(Theme::of(ui.ctx()).radius.lg),
        fill,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    if response.hovered() && !started {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut action = None;
    if let Some(player) = player {
        paint_file_words(
            ui,
            line,
            11.0 + 15.0 + 8.0 + PLAYER_INDENT,
            name,
            size,
            None,
        );
        let icon = if *started {
            Icon::Check
        } else {
            Icon::Download
        };
        let end = pos2(line.right() - 12.0 - 15.0, line.center().y - 7.5);
        icons::paint(ui.painter(), icon, end, 15.0, c.muted);
        let button =
            Rect::from_center_size(pos2(line.left() + 20.0, line.center().y), vec2(28.0, 28.0));
        action = player.paint(ui, row, button, id);
    } else {
        let icon = if *started {
            Icon::Check
        } else {
            Icon::Paperclip
        };
        paint_file_line(ui, line, icon, name, size, upload.as_ref());
    }
    if response.clicked() && !att.id.is_nil() && start_download(ui.ctx(), att.id) {
        action = Some(MediaAction::download(att));
    }
    if let Some(note) = note {
        // Under the name, past the paperclip, the row's padding under it.
        let at = pos2(
            line.left() + 11.0 + 15.0 + 8.0,
            line.bottom() - FILE_PAD / 2.0,
        );
        note.paint(ui.painter(), at);
        status(
            ui,
            Rect::from_min_size(at, note.size()),
            texts::video_unplayable(),
        );
    }
    if *opens {
        let label = texts::attachment_open();
        let block = Block::single(ui, label, STATE_STYLE, c.accent_text);
        let at = pos2(
            line.right() - 12.0 - block.width(),
            line.center().y - block.height() / 2.0,
        );
        if text_action(ui, at, label, egui::Role::Button, id.with("open")).clicked() {
            action = Some(MediaAction::OpenOutside {
                id: att.id,
                name: att.filename.clone(),
            });
        }
    }
    file_menu(ui, row, att).or(action)
}

/// The largest zoom, as a multiple of the picture's actual size.
const ZOOM_MAX: f32 = 4.0;

/// What the viewer's bar asks for, in the order of its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewerAction {
    Jump,
    CopyImage,
    CopyLink,
    Download,
    Close,
}

impl ViewerAction {
    fn look(self) -> (Icon, &'static str) {
        match self {
            Self::Jump => (Icon::Chat, texts::lightbox_jump()),
            Self::CopyImage => (Icon::Copy, texts::image_copy()),
            Self::CopyLink => (Icon::Link, texts::place_link_copy()),
            Self::Download => (Icon::Download, texts::attachment_download()),
            Self::Close => (Icon::Close, common::close()),
        }
    }
}

/// Shows the viewer `slot` holds and does what its bar asks for. It closes
/// for "Zur Nachricht springen", and the caller opens the message returned.
pub fn show_lightbox(
    ctx: &egui::Context,
    app: &mut crate::app::AppCtx,
    slot: &mut Option<Lightbox>,
) -> Option<Sender> {
    let view = slot.as_mut()?;
    // The sender's picture where they sent it (GEL-94).
    let picture = view.from.as_ref().and_then(|from| {
        app.client.with_state(|s| {
            let server = s.channel(from.channel).and_then(|c| c.server_id);
            s.shown(server, from.author, &from.name, from.avatar.as_deref())
                .avatar_url
                .map(str::to_owned)
        })
    });
    let action = lightbox(ctx, app.images, view, picture.as_deref())?;
    let Some(shown) = view.current() else {
        *slot = None;
        return None;
    };
    let client = app.client;
    match action {
        ViewerAction::Close => *slot = None,
        ViewerAction::Jump => return slot.take().and_then(|view| view.from),
        ViewerAction::CopyImage => super::clipboard::copy_image(ctx, client, &shown.url),
        ViewerAction::CopyLink => {
            let address = client.http().url(&shown.url);
            super::clipboard::copy_place_link(ctx, &address, app.toasts);
        }
        ViewerAction::Download => {
            // An attachment as a download; a preview's picture as it is.
            let url = if shown.is_attachment() {
                format!("{}?download=1", shown.url)
            } else {
                shown.url.clone()
            };
            let name = if shown.name.is_empty() {
                let file = shown.url.rsplit('/').next().unwrap_or("");
                file.split('?').next().unwrap_or("")
            } else {
                &shown.name
            };
            download(ctx, client, &url, name);
        }
    }
    None
}

/// The picture large over the window (components/ImageLightbox.tsx), under
/// a bar with the sender, the time, the filename, "n / m" and the buttons
/// of [`ViewerAction`]; Esc or a click beside it closes, ← and → (or the
/// buttons at the sides) step through the message's pictures, the wheel zooms
/// at the pointer, a click toggles the actual size and a drag moves a zoomed
/// picture. The 800 thumbnail stands in until the original has loaded.
fn lightbox(
    ctx: &egui::Context,
    images: &Images,
    view: &mut Lightbox,
    picture: Option<&str>,
) -> Option<ViewerAction> {
    let screen = ctx.content_rect();
    let mut action = ctx
        .input(|i| i.key_pressed(egui::Key::Escape))
        .then_some(ViewerAction::Close);
    let Some(item) = view.current().cloned() else {
        return Some(ViewerAction::Close);
    };
    let many = view.items.len() > 1;
    let (left, right, zoom_in, zoom_out, reset) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowLeft),
            i.key_pressed(egui::Key::ArrowRight),
            i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
            i.key_pressed(egui::Key::Minus),
            i.key_pressed(egui::Key::Num0),
        )
    });
    let area = egui::Area::new(egui::Id::unique("gelabber-lightbox"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min);
    // A modal <dialog>: the chat under it takes no clicks or Tab.
    ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
    crate::widgets::opener::dialog_shown(ctx, area.layer());
    let first = crate::widgets::field::mounted(ctx, egui::Id::unique("gelabber-lightbox-open"));
    let play = !crate::theme::motion::reduced(ctx);
    area.show(ctx, |ui| {
        let backdrop = ui.allocate_rect(screen, Sense::click());
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha(217));
        let stage = Rect::from_min_max(
            pos2(screen.left() + 16.0, screen.top() + 56.0),
            pos2(screen.right() - 16.0, screen.bottom() - 16.0),
        );
        // The original once it is there, else its thumbnail.
        let texture = match images.frame(ctx, &item.url, play, view.fit) {
            ImageState::Ready(t) => Some(t),
            _ => item
                .preview
                .as_deref()
                .and_then(|p| match images.get(ctx, p) {
                    ImageState::Ready(t) => Some(t),
                    _ => None,
                }),
        };
        // The picture's own size, image pixels as points like the chat
        // and web: the server's, else the original's texture, as the
        // thumbnail is smaller.
        let natural = item
            .size
            .or_else(|| images.natural(ctx, &item.url, view.fit))
            .or_else(|| texture.as_ref().map(|t| t.resolution_vec2()));
        let mut image_rect = None;
        // Where the alt caption was last frame: the wheel scrolls it there.
        let caption_id = egui::Id::unique("gelabber-lightbox-alt-rect");
        let caption_at: Option<Rect> = ctx.data(|d| d.get_temp(caption_id));
        if let (Some(t), Some(size)) = (texture, natural) {
            let fit = (stage.width() / size.x)
                .min(stage.height() / size.y)
                .min(1.0);
            let max = (ZOOM_MAX / fit).max(1.0);
            let pointer = ui.input(|i| i.pointer.hover_pos());
            let zoom_at = |view: &mut Lightbox, to: f32, at: Option<Pos2>| {
                let to = to.clamp(1.0, max);
                // The point under the pointer stays where it is.
                let at = at.unwrap_or(stage.center()) - stage.center();
                let k = to / view.zoom;
                view.pan = at - (at - view.pan) * k;
                view.zoom = to;
            };
            let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 200.0);
            // The caption scrolls itself.
            let over_caption = pointer.is_some_and(|p| caption_at.is_some_and(|c| c.contains(p)));
            if scroll != 0.0 && !over_caption && pointer.is_some_and(|p| stage.contains(p)) {
                zoom_at(view, view.zoom * (scroll * 0.004).exp(), pointer);
            }
            if zoom_in {
                zoom_at(view, view.zoom * 1.25, None);
            }
            if zoom_out {
                zoom_at(view, view.zoom / 1.25, None);
            }
            if reset {
                zoom_at(view, 1.0, None);
            }
            let shown = size * fit * view.zoom;
            // A zoomed picture covers the stage where it can, no further.
            let slack = ((shown - stage.size()) / 2.0).max(Vec2::ZERO);
            view.pan = view.pan.clamp(-slack, slack);
            let r = Rect::from_center_size(stage.center() + view.pan, shown);
            let clip = ui.painter().with_clip_rect(stage);
            clip.add(
                egui::epaint::RectShape::filled(r, CornerRadius::same(7), Color32::WHITE)
                    .with_texture(t.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))),
            );
            paint_capped_badge(ui, images, &item.url, view.fit, r.intersect(stage));
            let picture = ui.interact(
                r.intersect(stage),
                egui::Id::unique("gelabber-lightbox-picture"),
                Sense::click_and_drag(),
            );
            picture.widget_info(|| {
                let name = item.alt.as_deref().unwrap_or(&item.name);
                egui::WidgetInfo::labeled(
                    egui::Role::Image,
                    true,
                    if many {
                        texts::lightbox_label(view.index + 1, view.items.len(), name)
                    } else {
                        name.to_owned()
                    },
                )
            });
            if picture.dragged() && view.zoom > 1.0 {
                view.pan += picture.drag_delta();
            }
            if picture.clicked() {
                // Fitted ↔ actual size, at the click; at least 2x, also
                // for a picture that already fits (web's actualSize).
                let to = if view.zoom > 1.0 {
                    1.0
                } else {
                    (1.0 / fit).max(2.0).min(max)
                };
                zoom_at(view, to, picture.interact_pointer_pos());
            }
            if picture.hovered() {
                ui.ctx().set_cursor_icon(if picture.dragged() {
                    egui::CursorIcon::Grabbing
                } else if view.zoom > 1.0 {
                    egui::CursorIcon::ZoomOut
                } else {
                    egui::CursorIcon::ZoomIn
                });
            }
            image_rect = Some(r.intersect(stage));
        }
        if item.alt.is_none() {
            ctx.data_mut(|d| d.remove::<Rect>(caption_id));
        }
        if let Some(alt) = &item.alt {
            // The alt text under the picture (#575); read out as its label.
            let width = 640f32.min(screen.width() - 32.0) - 24.0;
            let body = Block::wrapped(ui, alt, crate::text::BODY, Color32::WHITE, width);
            // At most 30% of the window, then it scrolls (web: 30vh).
            let max_body = (screen.height() * 0.3 - 16.0).max(40.0);
            let shown = vec2(body.width(), body.height().min(max_body));
            let size = shown + vec2(24.0, 16.0);
            let at = pos2(
                screen.center().x - size.x / 2.0,
                screen.bottom() - 16.0 - size.y,
            );
            let caption = Rect::from_min_size(at, size);
            ui.painter().rect_filled(
                caption,
                corner(Theme::of(ui.ctx()).radius.lg),
                Color32::from_black_alpha(178),
            );
            let inner = Rect::from_min_size(caption.min + vec2(12.0, 8.0), shown);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("gelabber-lightbox-alt")
                    .max_height(shown.y)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (rect, _) = ui.allocate_exact_size(body.size(), Sense::hover());
                        body.paint(ui.painter(), rect.min);
                    });
            });
            ctx.data_mut(|d| d.insert_temp(caption_id, caption));
        }
        let white = Color32::WHITE;
        let quiet = Color32::from_white_alpha(200);
        let style = crate::text::BODY;
        // The buttons, right-aligned in the order of the keys.
        let buttons: Vec<ViewerAction> = [
            (view.from.is_some(), ViewerAction::Jump),
            (true, ViewerAction::CopyImage),
            (item.is_attachment(), ViewerAction::CopyLink),
            (true, ViewerAction::Download),
            (true, ViewerAction::Close),
        ]
        .into_iter()
        .filter_map(|(shown, button)| shown.then_some(button))
        .collect();
        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), 56.0));
        let mut x = bar.right() - 16.0 - buttons.len() as f32 * 48.0 + 8.0;
        let mut title_right = x - 8.0;
        let mut rings = Vec::new();
        let mut hovered = false;
        for button in buttons {
            let (icon, label) = button.look();
            let rect = Rect::from_min_size(pos2(x, bar.center().y - 20.0), Vec2::splat(40.0));
            x += 48.0;
            let id = egui::Id::unique("gelabber-lightbox-bar").with(label);
            let response = ui.interact(rect, id, Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let fill = if response.hovered() { 61 } else { 31 };
            ui.painter()
                .circle_filled(rect.center(), 20.0, Color32::from_white_alpha(fill));
            icons::paint_centered(ui.painter(), icon, rect, 18.0, white);
            Tooltip::new(label).on_hover(&response, Side::Below);
            // The close button has the focus, not the first one.
            if first && button == ViewerAction::Close {
                response.request_focus();
            }
            rings.push((rect, response.has_focus(), 20.0));
            hovered |= response.hovered();
            if response.clicked() {
                action = Some(button);
            }
        }
        if many {
            let count = Block::single(
                ui,
                &texts::lightbox_count(view.index + 1, view.items.len()),
                style,
                quiet,
            );
            title_right -= count.width() + 8.0;
            let at = pos2(title_right, bar.center().y - count.height() / 2.0);
            count.paint(ui.painter(), at);
            title_right -= 8.0;
        }
        let mut left_edge = bar.left() + 16.0;
        let line = |text: &str, style: TextStyle, color: Color32, width: f32| {
            let mut job = crate::text::job(text, style, color, Some(width.max(10.0)));
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            Block::new(ui, job, style)
        };
        if let Some(from) = &view.from {
            let avatar =
                Rect::from_center_size(pos2(left_edge + 18.0, bar.center().y), Vec2::splat(36.0));
            let author = Some(from.author);
            super::row::paint_avatar(ui, images, avatar, author, &from.name, picture, 14.0);
            left_edge = avatar.right() + 8.0;
            let width = title_right - left_edge;
            let small = crate::text::META;
            let when = super::time::format_when(from.at, chrono::Utc::now());
            let when = Block::single(ui, &when, small, quiet);
            let name_style = crate::text::BODY.weight(600.0);
            let bot = BotLabel::of(ui, from.kind);
            let bot_w = bot_label::width(bot.as_ref());
            let room = width - when.width() - 8.0 - bot_w;
            let name = line(&from.name, name_style, white, room);
            let file = line(&item.name, small, white, width);
            let top = bar.center().y - (name.height() + file.height()) / 2.0;
            name.paint(ui.painter(), pos2(left_edge, top));
            if let Some(bot) = &bot {
                let mid = top + name.height() / 2.0;
                bot.paint(ui, pos2(left_edge + name.width(), mid));
            }
            let beside = pos2(
                left_edge + name.width() + bot_w + 8.0,
                top + name.height() - when.height() - 1.0,
            );
            when.paint(ui.painter(), beside);
            file.paint(ui.painter(), pos2(left_edge, top + name.height()));
            let text = Rect::from_min_size(pos2(left_edge, top), vec2(width.max(10.0), 36.0));
            let sender = egui::Id::unique("gelabber-lightbox-sender");
            let response = ui.interact(text, sender, Sense::hover());
            let who = bot_label::spoken(&from.name, from.kind);
            let said = format!("{who}, {}", super::time::format_full(from.at));
            crate::widgets::announce(&response, egui::Role::Label, &said);
        } else {
            let name = line(&item.name, style, white, title_right - left_edge);
            let at = pos2(left_edge, bar.center().y - name.height() / 2.0);
            name.paint(ui.painter(), at);
        }
        let keyboard = crate::widgets::keyboard_focus(ui.ctx());
        let mut stepped = 0;
        if many {
            for (by, label, x) in [
                (-1, texts::lightbox_previous(), stage.left() + 8.0),
                (1, texts::lightbox_next(), stage.right() - 8.0 - 44.0),
            ] {
                let r = Rect::from_min_size(pos2(x, stage.center().y - 22.0), vec2(44.0, 44.0));
                let resp = ui.interact(
                    r,
                    egui::Id::unique("gelabber-lightbox-step").with(by),
                    Sense::click(),
                );
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                let fill = if resp.hovered() { 72 } else { 46 };
                ui.painter()
                    .circle_filled(r.center(), 22.0, Color32::from_black_alpha(fill));
                ui.painter().circle_stroke(
                    r.center(),
                    22.0,
                    Stroke::new(1.0, Color32::from_white_alpha(40)),
                );
                // A chevron pointing the way it steps.
                let c = r.center();
                let d = 6.0 * by as f32;
                ui.painter().line(
                    vec![
                        c + vec2(-d / 2.0, -9.0),
                        c + vec2(d, 0.0),
                        c + vec2(-d / 2.0, 9.0),
                    ],
                    Stroke::new(2.0, white),
                );
                rings.push((r, resp.has_focus(), 22.0));
                hovered |= resp.hovered();
                if resp.clicked() {
                    stepped = by;
                }
            }
            if left {
                stepped = -1;
            }
            if right {
                stepped = 1;
            }
        }
        for (r, focused, radius) in rings {
            if focused && keyboard {
                crate::widgets::focus_ring(ui.painter(), r, radius, &Theme::of(ui.ctx()));
            }
        }
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let on_image = ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| image_rect.is_some_and(|r| r.contains(p)));
        if backdrop.clicked() && !on_image {
            action = Some(ViewerAction::Close);
        }
        if stepped != 0 {
            view.step(stepped);
        }
    });
    action
}

/// `gifBox`: at most 320×240, rounded.
pub fn gif_box(gif: &Gif) -> Vec2 {
    let (w, h) = (gif.width.max(1) as f32, gif.height.max(1) as f32);
    let scale = 1f32.min(320.0 / w).min(240.0 / h);
    vec2((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

/// A GIF message (`GifMessageButton`): it plays on its own ([`animate`]),
/// else the still with the "GIF" badge plays while hovered or focused; a
/// click starts or stops it for good.
pub fn paint_gif(
    ui: &mut Ui,
    images: &Images,
    gif: &Gif,
    still: &str,
    message: Uuid,
    rect: Rect,
    id: egui::Id,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui.interact(rect, id.with("gif"), Sense::click());
    let label = super::gif::label(gif);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, texts::gif_animation_label(&label))
    });
    let state = shown(ui.ctx());
    let chosen = state.lock().gifs.get(&message).copied();
    let pointed = response.hovered() || keyboard_focused(ui, response.id);
    let playing = picture_plays(chosen, animate(ui), pointed);
    if response.clicked() {
        state.lock().gifs.insert(message, !playing);
    }
    let played = images.client().http().gif_media_url(&gif.url);
    let url = if playing { played.as_str() } else { still };
    ui.painter()
        .rect_filled(rect, corner(theme.radius.lg), c.panel);
    match images.frame(ui.ctx(), url, playing, Fit::Inline) {
        ImageState::Ready(texture) => {
            ui.painter().add(
                egui::epaint::RectShape::filled(
                    rect.shrink(1.0),
                    CornerRadius::same(6),
                    Color32::WHITE,
                )
                .with_texture(
                    texture.id(),
                    cover_uv(texture.resolution_vec2(), rect.size()),
                ),
            );
        }
        _ => {
            let block = Block::single(ui, "GIF", crate::text::UI.weight(600.0), c.muted);
            block.paint(ui.painter(), rect.center() - block.size() / 2.0);
        }
    }
    ui.painter().rect_stroke(
        rect,
        corner(theme.radius.lg),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    if !playing {
        paint_gif_badge(ui, rect);
    }
    paint_capped_badge(ui, images, url, Fit::Inline, rect);
    if !gif.title.is_empty() {
        crate::widgets::Tooltip::new(&gif.title)
            .on_hover(&response, crate::widgets::tooltip::Side::Above);
    }
}

/// Paused: the "GIF" badge bottom-left (`.lr-message-gif-badge`).
fn paint_gif_badge(ui: &Ui, rect: Rect) {
    let badge_text = Block::single(ui, "GIF", crate::text::TIME.weight(600.0), Color32::WHITE);
    let badge = Rect::from_min_size(
        pos2(
            rect.left() + 6.0,
            rect.bottom() - 6.0 - badge_text.height() - 2.0,
        ),
        vec2(badge_text.width() + 12.0, badge_text.height() + 2.0),
    );
    ui.painter()
        .rect_filled(badge, CornerRadius::same(5), Color32::from_black_alpha(166));
    badge_text.paint(ui.painter(), pos2(badge.left() + 6.0, badge.top() + 1.0));
}

/// `hidesLinkText` (web/src/messages/previews.ts): exactly one preview, a
/// picture, and the trimmed text is one paragraph holding one link that is
/// not suppressed and spans all of it (`markdown::parse_message`). The
/// picture then stands for the message, as an uploaded image does.
pub fn hides_link_text(content: &str, previews: &[LinkPreview]) -> bool {
    use super::markdown::{Block as Md, Inline};
    let [preview] = previews else {
        return false;
    };
    // Without its picture no card is drawn (`layout_previews`): the address
    // is all there is to show.
    if preview.kind != PreviewKind::Image || preview.image.is_none() {
        return false;
    }
    let text = content.trim();
    match super::markdown::parse_message(text).as_slice() {
        [Md::Paragraph(inline)] => matches!(
            inline.as_slice(),
            [Inline::Link { text: link, suppressed: false, .. }] if link == text
        ),
        _ => false,
    }
}

/// `linkFileName`: the last non-empty path segment, percent-decoded and
/// trimmed. As `decodeURIComponent`, a broken escape or escapes that are no
/// UTF-8 give no name, and the caller names the host instead.
fn link_file_name(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let segment = url.path_segments()?.rev().find(|s| !s.is_empty())?;
    let raw = segment.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (raw[at], raw.get(at + 1), raw.get(at + 2)) {
            (b'%', Some(&high), Some(&low)) if hex(high).is_some() && hex(low).is_some() => {
                bytes.push((hex(high)? * 16 + hex(low)?) as u8);
                at += 3;
            }
            (b'%', _, _) => return None,
            (byte, _, _) => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    let name = String::from_utf8(bytes).ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Laid-out link previews.
pub struct Previews {
    cards: Vec<(f32, Shape)>,
    pub height: f32,
}

/// One preview as it is drawn.
enum Shape {
    /// A page: today's card.
    Page(Box<Card>),
    /// A direct picture link: the picture alone (GEL-159).
    Picture(Box<PictureCard>),
    /// A direct video or audio link: a card that opens it (GEL-159).
    Media(Box<MediaCard>),
    /// The card of a link in a spoiler, until it is revealed (GEL-112).
    Covered(CoveredCard),
}

struct CoveredCard {
    reveals: egui::Id,
    label: Block,
    size: Vec2,
}

struct PictureCard {
    url: String,
    image: String,
    name: String,
    animated: bool,
    size: Vec2,
    /// The address, wrapped to the box: shown when the picture failed.
    address: Block,
}

struct MediaCard {
    url: String,
    site: Block,
    title: Block,
    note: Block,
    video: bool,
    size: Vec2,
}

struct Card {
    url: String,
    /// The title, else the host: what its pictures are called.
    name: String,
    stripe: Color32,
    site: Block,
    author: Option<Block>,
    title: Option<Block>,
    description: Option<Block>,
    date: Option<Block>,
    /// Each picture and its place in the card.
    images: Vec<(String, Rect)>,
    youtube: bool,
    size: Vec2,
}

/// Left of a card's text: the 3px bar and the padding.
const CARD_TEXT_X: f32 = 3.0 + 12.0;
const CARD_PAD_Y: f32 = 11.0;
/// `.lr-preview-tiles`: the height of a row and the space between tiles.
const TILE_H: f32 = 100.0;
const TILE_GAP: f32 = 4.0;

/// The places of two to four pictures in `width`, as `.lr-preview-tiles`:
/// two side by side; of three the first beside the other two; four as a
/// square.
fn tiles(count: usize, width: f32) -> Vec<Rect> {
    let tile = vec2((width - TILE_GAP) / 2.0, TILE_H);
    let cell = |column: usize, row: usize| {
        let step = tile + Vec2::splat(TILE_GAP);
        Rect::from_min_size(pos2(column as f32 * step.x, row as f32 * step.y), tile)
    };
    match count {
        3 => vec![cell(0, 0).union(cell(0, 1)), cell(1, 0), cell(1, 1)],
        _ => (0..count).map(|n| cell(n % 2, n / 2)).collect(),
    }
}

/// The bar at the left of a page's card: the page's own colour where it
/// stands out from the card (3:1, WCAG 1.4.11), else the accent's.
fn stripe(theme_color: Option<&str>, c: &Colors) -> Color32 {
    theme_color
        .and_then(|hex| Color32::from_hex(hex).ok())
        .filter(|color| contrast(*color, c.panel) >= 3.0)
        .unwrap_or(mix(c.border, c.accent, 0.7))
}

fn host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_owned())
        })
        .unwrap_or_default()
}

/// The cards under `message`.
pub fn layout_previews(
    ui: &Ui,
    message: Uuid,
    previews: &[LinkPreview],
    width: f32,
    spoilers_shown: bool,
) -> Option<Previews> {
    if previews.is_empty() {
        return None;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let card_w = width.min(432.0);
    let mut cards = Vec::new();
    let mut y = 0.0;
    for p in previews.iter().take(3) {
        let shape = match (p.kind, &p.image) {
            _ if preview_covered(ui.ctx(), message, p, spoilers_shown) => {
                let label = Block::single(ui, texts::attachment_spoiler(), SPOILER_STYLE, c.text);
                Some(Shape::Covered(CoveredCard {
                    reveals: preview_id(message, &p.url),
                    size: vec2(11.0 + 15.0 + 8.0 + label.width() + 13.0, FILE_H),
                    label,
                }))
            }
            (PreviewKind::Image, Some(image)) => {
                let size = pictures::fit(vec2(image.width as f32, image.height as f32), width).0;
                let address = Block::wrapped(
                    ui,
                    &p.url,
                    crate::text::UI.weight(400.0),
                    c.accent_text,
                    (size.x - 16.0).max(1.0),
                );
                Some(Shape::Picture(Box::new(PictureCard {
                    url: p.url.clone(),
                    image: image.url.clone(),
                    name: link_file_name(&p.url).unwrap_or_else(|| host(&p.url)),
                    animated: image.animated,
                    size,
                    address,
                })))
            }
            (PreviewKind::Video | PreviewKind::Audio, _) => {
                let inner = card_w - 3.0 - 1.0 - 24.0;
                let site_name = host(&p.url);
                let small = crate::text::META;
                let site = Block::wrapped(ui, &site_name, small, c.muted, inner);
                let title = Block::wrapped(
                    ui,
                    p.title.as_deref().unwrap_or(&site_name),
                    crate::text::BODY.weight(600.0),
                    c.accent_text,
                    inner,
                );
                let note = Block::wrapped(
                    ui,
                    &texts::preview_loads_from(&site_name),
                    small,
                    c.muted,
                    inner,
                );
                let text_h = site.height() + 2.0 + title.height() + 2.0 + note.height();
                Some(Shape::Media(Box::new(MediaCard {
                    url: p.url.clone(),
                    site,
                    title,
                    note,
                    video: p.kind == PreviewKind::Video,
                    size: vec2(card_w, 22.0 + text_h + 10.0 + 40.0),
                })))
            }
            // A picture without its picture (the web drops it), or a page.
            (PreviewKind::Image, None) => continue,
            (PreviewKind::Page, _) => None,
        };
        if let Some(shape) = shape {
            if !cards.is_empty() {
                y += 6.0;
            }
            let h = match &shape {
                Shape::Picture(p) => p.size.y,
                Shape::Media(m) => m.size.y,
                Shape::Page(card) => card.size.y,
                Shape::Covered(card) => card.size.y,
            };
            cards.push((y, shape));
            y += h;
            continue;
        }
        let youtube = p.youtube_id.is_some();
        let images: Vec<_> = p.image.iter().chain(p.more_images.iter().take(3)).collect();
        // A YouTube card has the one picture its play button lies on.
        let images = if youtube {
            &images[..images.len().min(1)]
        } else {
            &images[..]
        };
        let gallery = images.len() > 1;
        let large = youtube || gallery || images.first().is_some_and(|i| i.width >= 400);
        let thumb = !images.is_empty() && !large;
        let inner = card_w - 3.0 - 1.0 - 24.0;
        let text_w = if thumb { inner - 80.0 - 10.0 } else { inner };
        let host = host(&p.url);
        let small =
            |text: &str, color: Color32| Block::wrapped(ui, text, crate::text::META, color, text_w);
        let quiet = mix(c.muted, c.text, 0.85);
        let site = small(p.site_name.as_deref().unwrap_or(&host), c.muted);
        let author = p.author.as_deref().map(|author| small(author, quiet));
        let date = p
            .published_on
            .as_deref()
            .and_then(super::time::page_day)
            .map(|day| small(&day, c.muted));
        let title = p.title.as_deref().map(|t| {
            Block::wrapped(
                ui,
                t,
                crate::text::BODY.weight(600.0),
                c.accent_text,
                text_w,
            )
        });
        let description = p.description.as_deref().map(|d| {
            let mut job = crate::text::job(d, crate::text::UI.weight(400.0), quiet, Some(text_w));
            job.wrap.max_rows = 4;
            Block::new(ui, job, crate::text::UI.weight(400.0))
        });
        let text_h = site.height()
            + [&author, &title, &description, &date]
                .into_iter()
                .flatten()
                .map(|block| 2.0 + block.height())
                .sum::<f32>();
        let below = pos2(CARD_TEXT_X, CARD_PAD_Y + text_h + 10.0);
        let places = match images {
            // Also without its thumbnail: the player's room stays.
            _ if youtube => vec![Rect::from_min_size(below, vec2(inner, inner * 9.0 / 16.0))],
            _ if gallery => tiles(images.len(), inner)
                .into_iter()
                .map(|tile| tile.translate(below.to_vec2()))
                .collect(),
            [] => Vec::new(),
            [_] if thumb => vec![Rect::from_min_size(
                pos2(card_w - 13.0 - 80.0, CARD_PAD_Y),
                vec2(80.0, 80.0),
            )],
            [image, ..] => {
                let height = inner * image.height as f32 / image.width.max(1) as f32;
                vec![Rect::from_min_size(below, vec2(inner, height.min(160.0)))]
            }
        };
        let bottom = places
            .iter()
            .map(Rect::bottom)
            .fold(CARD_PAD_Y + text_h, f32::max);
        let size = vec2(card_w, bottom + CARD_PAD_Y);
        if !cards.is_empty() {
            y += 6.0;
        }
        cards.push((
            y,
            Shape::Page(Box::new(Card {
                url: p.url.clone(),
                name: p.title.clone().unwrap_or(host),
                stripe: stripe(p.theme_color.as_deref(), &c),
                site,
                author,
                title,
                description,
                date,
                images: images.iter().map(|i| i.url.clone()).zip(places).collect(),
                youtube,
                size,
            })),
        ));
        y += size.y;
    }
    // Every preview was a picture without its picture: nothing to place.
    if cards.is_empty() {
        return None;
    }
    Some(Previews { cards, height: y })
}

impl Previews {
    /// Paints the cards; their texts are selectable, added to `text`. With
    /// `remove`, the message they are under, each carries the ✕ that takes
    /// all of them off it: the reader wrote it or may manage messages.
    pub fn paint(
        &self,
        ui: &mut Ui,
        images: &Images,
        origin: Pos2,
        id: egui::Id,
        remove: Option<Uuid>,
        text: &mut Option<egui::Response>,
    ) -> Option<MediaAction> {
        let mut action = None;
        for (n, (y, shape)) in self.cards.iter().enumerate() {
            let at = pos2(origin.x, origin.y + y);
            let id = id.with(("preview", n));
            let (asked, size) = match shape {
                Shape::Page(card) => (card.paint(ui, images, at, id, text), card.size),
                Shape::Picture(picture) => (picture.paint(ui, images, at, id), picture.size),
                Shape::Media(media) => (media.paint(ui, at, id, text), media.size),
                Shape::Covered(card) => {
                    let rect = paint_covered_row(ui, &card.label, card.size, at);
                    if cover_button(ui, rect, id) {
                        reveal(ui.ctx(), [card.reveals]);
                    }
                    // The ✕ stands beside it.
                    (None, card.size + vec2(4.0 + 20.0 + 5.0, 0.0))
                }
            };
            action = asked.or(action);
            if let Some(message) = remove {
                let mut card = Rect::from_min_size(at, size);
                if matches!(shape, Shape::Covered(_)) {
                    card = card.shrink2(vec2(0.0, (card.height() - 30.0) / 2.0));
                }
                let on_picture = matches!(shape, Shape::Picture(_));
                if remove_button(ui, card, on_picture, id.with("remove")) {
                    action = Some(MediaAction::RemovePreviews(message));
                }
            }
        }
        action
    }
}

/// `.lr-preview-remove`: the ✕ in the top right corner of `card`, seen while
/// the pointer is on the card or the button has the focus. True on a click.
fn remove_button(ui: &Ui, card: Rect, on_picture: bool, id: egui::Id) -> bool {
    let rect = Rect::from_min_size(
        pos2(card.right() - 5.0 - 20.0, card.top() + 5.0),
        Vec2::splat(20.0),
    );
    // Registered also while unseen, so Tab and AccessKit reach it.
    let response = ui.interact(rect, id, Sense::click());
    let label = texts::preview_remove();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if !(ui.rect_contains_pointer(card) || response.has_focus()) {
        return false;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let fill = match (response.hovered(), on_picture) {
        (true, _) => c.hover,
        (false, true) => c.panel,
        (false, false) => Color32::TRANSPARENT,
    };
    ui.painter().circle_filled(rect.center(), 10.0, fill);
    let color = if response.hovered() { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), Icon::Close, rect, 12.0, color);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 10.0, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    crate::widgets::Tooltip::new(label)
        .on_hover_or_focus(&response, crate::widgets::tooltip::Side::Above);
    response.clicked()
}

impl Card {
    /// The frame, then site, author, title, description and date, then the
    /// pictures.
    fn paint(
        &self,
        ui: &mut Ui,
        images: &Images,
        at: Pos2,
        id: egui::Id,
        text: &mut Option<egui::Response>,
    ) -> Option<MediaAction> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let mut action = None;
        let rect = Rect::from_min_size(at, self.size);
        let painter = ui.painter();
        painter.rect(
            rect,
            corner(theme.radius.xs),
            c.panel,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_max(rect.min, pos2(rect.left() + 3.0, rect.bottom())),
            CornerRadius {
                nw: 5,
                sw: 5,
                ne: 0,
                se: 0,
            },
            self.stripe,
        );
        let x = rect.left() + CARD_TEXT_X;
        let mut ty = rect.top() + CARD_PAD_Y;
        let mut line = |ui: &mut Ui, block: &Block, ty: &mut f32, key: &str| {
            let at = pos2(x, *ty);
            let selection = block.select(ui, id.with(key), at);
            block.paint_selectable(ui, &selection, at);
            crate::text::join(text, selection);
            *ty += block.height() + 2.0;
        };
        line(ui, &self.site, &mut ty, "site");
        if let Some(author) = &self.author {
            line(ui, author, &mut ty, "author");
        }
        if let Some(title) = &self.title {
            let title_rect = Rect::from_min_size(pos2(x, ty), title.size());
            line(ui, title, &mut ty, "title-text");
            // Selectable like a link in a message: the link on top.
            let response = ui.interact(title_rect, id.with("title"), Sense::click());
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                crate::widgets::link::underline(
                    ui.painter(),
                    crate::text::BODY.weight(600.0),
                    title_rect.top(),
                    x,
                    title_rect.right(),
                    c.accent_text,
                );
            }
            if response.clicked() {
                action = Some(MediaAction::External(self.url.clone()));
            }
        }
        if let Some(description) = &self.description {
            line(ui, description, &mut ty, "description");
        }
        if let Some(date) = &self.date {
            line(ui, date, &mut ty, "date");
        }
        for (n, (url, place)) in self.images.iter().enumerate() {
            let place = place.translate(at.to_vec2());
            if self.youtube {
                ui.painter()
                    .rect_filled(place, corner(theme.radius.xs), Color32::BLACK);
            }
            if let ImageState::Ready(t) = images.shown(ui.ctx(), url, Fit::Inline) {
                crate::images::paint_cover(ui.painter(), place, CornerRadius::same(5), &t);
            }
            let response = ui.interact(place, id.with(("image", n)), Sense::click());
            response.widget_info(|| {
                let label = match self.images.len() {
                    _ if self.youtube => texts::preview_play_titled_label(&self.name),
                    1 => texts::preview_enlarge_label(&self.name),
                    total => texts::preview_enlarge_nth_label(n + 1, total, &self.name),
                };
                egui::WidgetInfo::labeled(egui::Role::Button, true, label)
            });
            if self.youtube {
                let badge = Rect::from_center_size(place.center(), vec2(56.0, 40.0));
                let fill = if response.hovered() {
                    Color32::from_rgb(0xcc, 0, 0)
                } else {
                    Color32::from_black_alpha(178)
                };
                ui.painter()
                    .rect_filled(badge, CornerRadius::same(10), fill);
                icons::paint_centered(ui.painter(), Icon::Play, badge, 18.0, Color32::WHITE);
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(if self.youtube {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::ZoomIn
                });
            }
            if response.clicked() {
                action = Some(if self.youtube {
                    MediaAction::External(self.url.clone())
                } else {
                    let picture = |(url, _): &(String, Rect)| Picture {
                        url: url.clone(),
                        preview: None,
                        name: self.name.clone(),
                        size: None,
                        alt: None,
                    };
                    MediaAction::Open(Lightbox::new(self.images.iter().map(picture).collect(), n))
                });
            }
        }
        action
    }
}

impl PictureCard {
    /// The picture in the box of a single attachment: a still one opens
    /// large, an animated one plays and stops (GIF message). A picture that
    /// did not load shows the address instead, which the text hides.
    fn paint(&self, ui: &mut Ui, images: &Images, at: Pos2, id: egui::Id) -> Option<MediaAction> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let rect = Rect::from_min_size(at, self.size);
        let response = ui.interact(rect, id, Sense::click());
        if images.failed(ui.ctx(), &self.image, Fit::Inline) {
            ui.painter()
                .rect_filled(rect, corner(theme.radius.lg), c.panel);
            ui.painter().rect_stroke(
                rect,
                corner(theme.radius.lg),
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            // The box keeps its height (rows are measured once); a long
            // address is cut at its edge.
            self.address.paint(
                &ui.painter().with_clip_rect(rect),
                pos2(rect.left() + 8.0, rect.top() + 6.0),
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &self.url));
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            return response
                .clicked()
                .then(|| MediaAction::External(self.url.clone()));
        }
        let playing = self.animated && {
            let chosen = shown(ui.ctx()).lock().pictures.get(&id).copied();
            let pointed = response.hovered() || keyboard_focused(ui, id);
            picture_plays(chosen, animate(ui), pointed)
        };
        ui.painter()
            .rect_filled(rect, corner(theme.radius.lg), c.panel);
        if let ImageState::Ready(texture) =
            images.frame(ui.ctx(), &self.image, playing, Fit::Inline)
        {
            let inner = rect.shrink(1.0);
            crate::images::paint_cover(ui.painter(), inner, CornerRadius::same(6), &texture);
        }
        ui.painter().rect_stroke(
            rect,
            corner(theme.radius.lg),
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        paint_capped_badge(ui, images, &self.image, Fit::Inline, rect);
        if self.animated {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    texts::gif_animation_label(&self.name),
                )
            });
            if !playing {
                paint_gif_badge(ui, rect);
            }
            if response.clicked() {
                shown(ui.ctx()).lock().pictures.insert(id, !playing);
            }
            return None;
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                texts::attachment_enlarge_label(&self.name),
            )
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
        }
        response
            .clicked()
            .then(|| MediaAction::Open(Lightbox::single(self.image.clone(), self.name.clone())))
    }
}

impl MediaCard {
    /// The card of a video or audio link: site, title and where it loads
    /// from, then the play badge of the YouTube card. The app has no
    /// player: title and badge open the link in the browser.
    fn paint(
        &self,
        ui: &mut Ui,
        at: Pos2,
        id: egui::Id,
        text: &mut Option<egui::Response>,
    ) -> Option<MediaAction> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let mut action = None;
        let rect = Rect::from_min_size(at, self.size);
        ui.painter().rect(
            rect,
            corner(theme.radius.xs),
            c.panel,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        ui.painter().rect_filled(
            Rect::from_min_max(rect.min, pos2(rect.left() + 3.0, rect.bottom())),
            CornerRadius {
                nw: 5,
                sw: 5,
                ne: 0,
                se: 0,
            },
            mix(c.border, c.accent, 0.7),
        );
        let x = rect.left() + 3.0 + 12.0;
        let mut ty = rect.top() + 11.0;
        let site_at = pos2(x, ty);
        let site = self.site.select(ui, id.with("site"), site_at);
        self.site.paint_selectable(ui, &site, site_at);
        crate::text::join(text, site);
        ty += self.site.height() + 2.0;
        let title_rect = Rect::from_min_size(pos2(x, ty), self.title.size());
        let selection = self.title.select(ui, id.with("title-text"), title_rect.min);
        let response = ui.interact(title_rect, id.with("title"), Sense::click());
        self.title.paint_selectable(ui, &selection, title_rect.min);
        crate::text::join(text, selection);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            crate::widgets::link::underline(
                ui.painter(),
                crate::text::BODY.weight(600.0),
                ty,
                x,
                x + self.title.width(),
                c.accent_text,
            );
        }
        if response.clicked() {
            action = Some(MediaAction::External(self.url.clone()));
        }
        ty += self.title.height() + 2.0;
        let note_at = pos2(x, ty);
        let note = self.note.select(ui, id.with("note"), note_at);
        self.note.paint_selectable(ui, &note, note_at);
        crate::text::join(text, note);
        ty += self.note.height() + 10.0;
        let badge = Rect::from_min_size(pos2(x, ty), vec2(56.0, 40.0));
        let play = ui.interact(badge, id.with("play"), Sense::click());
        play.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                if self.video {
                    texts::preview_play_label()
                } else {
                    texts::preview_play_audio_label()
                },
            )
        });
        let fill = if play.hovered() {
            Color32::from_rgb(0xcc, 0, 0)
        } else {
            Color32::from_black_alpha(178)
        };
        ui.painter()
            .rect_filled(badge, CornerRadius::same(10), fill);
        icons::paint_centered(ui.painter(), Icon::Play, badge, 18.0, Color32::WHITE);
        if play.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if play.clicked() {
            action = Some(MediaAction::External(self.url.clone()));
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    /// "Öffnen" goes by the name the file is saved under: a name that
    /// loses its extension there is no video and no audio.
    #[test]
    fn a_name_saved_without_its_extension_is_no_video() {
        for (name, kind) in [("..mp4", "video/mp4"), (".mp3", "audio/mpeg")] {
            let att = attachment(1, name, kind);
            assert!(
                !named_as(&att, VIDEO_KINDS) && !named_as(&att, AUDIO_KINDS),
                "{name}"
            );
        }
        assert!(is_video(&attachment(1, "Urlaub.mp4", "video/mp4")));
        assert!(is_video(&attachment(1, "..Urlaub.mp4", "video/mp4")));
    }

    fn attachment(id: u128, name: &str, content_type: &str) -> Attachment {
        Attachment {
            id: Uuid::from_u128(id),
            filename: name.into(),
            content_type: content_type.into(),
            size: 2048,
            ..Default::default()
        }
    }

    /// Draws `attachments` as a message row does, against a server that
    /// is not there: every picture fails.
    fn harness<'a>(
        attachments: Vec<Attachment>,
        uploads: Option<Vec<UploadState>>,
    ) -> (egui_kittest::Harness<'a>, Images) {
        served_harness(attachments, uploads, "http://127.0.0.1:9")
    }

    /// [`harness`] with pictures from `origin`.
    fn served_harness<'a>(
        attachments: Vec<Attachment>,
        uploads: Option<Vec<UploadState>>,
        origin: &str,
    ) -> (egui_kittest::Harness<'a>, Images) {
        let client = gelabber_client::Client::new(origin).expect("client");
        let images = Images::new(client);
        let drawn = images.clone();
        let harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 500.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                let media = layout(
                    ui,
                    &drawn,
                    player::tests::no_call(),
                    &attachments,
                    600.0,
                    Around {
                        uploads: uploads.as_deref(),
                        ..Default::default()
                    },
                );
                if let Some(media) = media {
                    let mut text = None;
                    let _ = media.paint(
                        ui,
                        &drawn,
                        pos2(10.0, 10.0),
                        egui::Id::unique("t"),
                        &mut text,
                    );
                }
            });
        (harness, images)
    }

    fn settle(harness: &mut egui_kittest::Harness<'_>, images: &Images) {
        crate::app::testkit::eventually("the images", || {
            harness.step();
            !images.busy()
        });
        harness.run_steps(3);
    }

    /// A preview as the server sends it (GEL-159).
    fn link_preview(url: &str, kind: PreviewKind) -> LinkPreview {
        LinkPreview {
            url: url.into(),
            kind,
            title: None,
            description: None,
            site_name: None,
            image: None,
            more_images: Vec::new(),
            author: None,
            published_on: None,
            theme_color: None,
            youtube_id: None,
            spoiler: false,
        }
    }

    /// A page's card with `count` pictures, `/api/previews/x/0` and on.
    fn page_preview(count: usize) -> LinkPreview {
        let mut images = (0..count).map(|n| gelabber_client::PreviewImage {
            url: format!("/api/previews/x/{n}"),
            width: 1200,
            height: 630,
            animated: false,
        });
        LinkPreview {
            title: Some("Artikel".into()),
            image: images.next(),
            more_images: images.collect(),
            ..link_preview("https://a.example/artikel", PreviewKind::Page)
        }
    }

    fn picture_preview(url: &str, animated: bool) -> LinkPreview {
        LinkPreview {
            image: Some(gelabber_client::PreviewImage {
                url: "/api/previews/x/y".into(),
                width: 1200,
                height: 630,
                animated,
            }),
            ..link_preview(url, PreviewKind::Image)
        }
    }

    /// A small PNG to serve as a stored preview picture.
    fn small_png() -> Vec<u8> {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 2, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        png
    }

    fn serve_attachment(id: Uuid, bytes: Vec<u8>) -> String {
        let path: &'static str = attachment_url(id).leak();
        crate::images::tests::serve(vec![(path, bytes)])
    }

    /// A theme file shows the theme (GEL-224) in the room its text had while
    /// it loaded; one that is none, or is only called something else, stays
    /// a text file.
    #[test]
    fn a_theme_file_shows_the_theme() {
        const THEME: &str = r##"{"version":1,"id":"custom-1","name":"Strand","mode":"light",
            "style":"soft","colors":{"background":"#fdf6e3","panel":"#f5ecd2",
            "surface":"#ebe0c2","rail":"#e5d9b8","text":"#2b2a26","muted":"#5c5747",
            "accent":"#0b6e99","border":"#cfc3a0"}}"##;
        // Takes the request and never answers.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let silent = format!("http://{}", listener.local_addr().expect("its address"));
        let card = "Theme „Strand“";
        for (name, text, shown) in [
            ("Strand.gelabber-theme.json", THEME, true),
            ("Strand.Gelabber-Theme.JSON", THEME, true),
            ("Strand.gelabber-theme.json", r#"{"name":"Strand"}"#, false),
            ("Strand.json", THEME, false),
        ] {
            let theme = attachment(1, name, "application/json");
            let origin = serve_attachment(theme.id, text.into());
            // Where the file under it starts tells how high it is.
            let files = vec![theme, attachment(2, "danach.zip", "application/zip")];
            let under = |h: &egui_kittest::Harness<'_>| {
                let label = format!("danach.zip {}", format_size(2048));
                h.get_by_label(&label).rect().top()
            };
            let (loading, _) = served_harness(files.clone(), None, &silent);
            assert!(loading.query_by_label(card).is_none());
            let (mut harness, images) = served_harness(files, None, &origin);
            settle(&mut harness, &images);
            assert_eq!(harness.query_by_label(card).is_some(), shown, "{name}");
            let open = format!("Öffnen: {name}");
            assert_eq!(harness.query_by_label(&open).is_none(), shown, "{name}");
            if shown {
                let moved = under(&harness) - under(&loading);
                assert!(moved.abs() < 0.5, "{name} moves by {moved}");
            }
        }
    }

    fn two_frames() -> Vec<u8> {
        crate::images::tests::animated_gif(1, 1, 2)
    }

    type Clicked = Arc<Mutex<Option<MediaAction>>>;

    /// Draws `previews` as a message row does, in a 600 wide column, with
    /// pictures from `origin`; keeps the last action a click asked for.
    fn preview_harness<'a>(
        previews: Vec<LinkPreview>,
        origin: &str,
    ) -> (egui_kittest::Harness<'a>, Images, Clicked) {
        let images = Images::new(gelabber_client::Client::new(origin).expect("client"));
        let drawn = images.clone();
        let clicked: Clicked = Arc::default();
        let keep = clicked.clone();
        let harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 500.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                if let Some(cards) = layout_previews(ui, Uuid::nil(), &previews, 600.0, false) {
                    let mut text = None;
                    if let Some(action) = cards.paint(
                        ui,
                        &drawn,
                        pos2(10.0, 10.0),
                        egui::Id::unique("previews"),
                        None,
                        &mut text,
                    ) {
                        *keep.lock() = Some(action);
                    }
                }
            });
        (harness, images, clicked)
    }

    #[test]
    fn only_a_picture_link_hides_its_address() {
        let url = "https://pics.example/katze.gif";
        let picture = vec![picture_preview(url, false)];
        assert!(hides_link_text(url, &picture));
        assert!(hides_link_text(&format!("  {url}\n"), &picture));
        for content in [
            format!("schau {url}"),
            format!("{url}!"),
            format!("<{url}>"),
            format!("||{url}||"),
            format!("{url} https://pics.example/b.gif"),
        ] {
            assert!(!hides_link_text(&content, &picture), "{content}");
        }
        let page = vec![LinkPreview {
            kind: PreviewKind::Page,
            ..picture[0].clone()
        }];
        assert!(!hides_link_text(url, &page));
        assert!(!hides_link_text(url, &[]));
        let two = vec![picture[0].clone(), picture[0].clone()];
        assert!(!hides_link_text(url, &two));
        // A picture preview that lost its picture draws no card: the
        // address must stay, or the message would be empty.
        let bare = vec![LinkPreview {
            image: None,
            ..picture[0].clone()
        }];
        assert!(!hides_link_text(url, &bare));
        let ctx = egui::Context::default();
        let mut laid_out = true;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::fonts::install(ui.ctx());
            laid_out = layout_previews(ui, Uuid::nil(), &bare, 600.0, false).is_some();
        });
        output.textures_delta.clear();
        assert!(!laid_out, "no card, so no space kept for one");
    }

    #[test]
    fn a_page_names_its_author_and_day() {
        let page = LinkPreview {
            author: Some("Ada, Ben".into()),
            published_on: Some("2026-03-01".into()),
            ..page_preview(0)
        };
        let plain = page_preview(0);
        let (harness, ..) = preview_harness(vec![page, plain], "http://127.0.0.1:9");
        // One card with both lines; the other has neither.
        assert_eq!(harness.query_all_by_label("a.example").count(), 2);
        assert_eq!(harness.query_all_by_label("Ada, Ben").count(), 1);
        assert_eq!(harness.query_all_by_label("1. März 2026").count(), 1);
    }

    #[test]
    fn a_page_with_several_pictures_opens_the_one_clicked() {
        let (mut harness, _, clicked) =
            preview_harness(vec![page_preview(4)], "http://127.0.0.1:9");
        let place = |harness: &egui_kittest::Harness<'_>, n: usize| {
            harness
                .get_by_label(&format!("Bild {n} von 4 vergrößern: Artikel"))
                .rect()
        };
        let [first, second, third, fourth] = [1, 2, 3, 4].map(|n| place(&harness, n));
        assert!(second.left() > first.right() && second.top() == first.top());
        assert!(third.top() > first.bottom() && third.left() == first.left());
        assert!(fourth.top() == third.top() && fourth.left() == second.left());
        harness
            .get_by_label("Bild 3 von 4 vergrößern: Artikel")
            .click();
        harness.run_steps(2);
        match clicked.lock().take() {
            Some(MediaAction::Open(Lightbox {
                items, index: 2, ..
            })) => {
                let urls: Vec<_> = items.iter().map(|item| item.url.as_str()).collect();
                assert_eq!(urls, [0, 1, 2, 3].map(|n| format!("/api/previews/x/{n}")));
                assert!(items.iter().all(|item| item.name == "Artikel"));
            }
            _ => panic!("the third picture does not open large"),
        }
    }

    /// Cards without the new fields keep their size: 22 for the padding,
    /// the text, and a banner of at most 160 below it.
    #[test]
    fn a_card_with_one_picture_keeps_its_banner() {
        let height = |preview: LinkPreview| {
            let ctx = egui::Context::default();
            let mut height = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                crate::fonts::install(ui.ctx());
                height = layout_previews(
                    ui,
                    Uuid::nil(),
                    std::slice::from_ref(&preview),
                    600.0,
                    false,
                )
                .expect("laid out")
                .height;
            });
            output.textures_delta.clear();
            height
        };
        let text = height(page_preview(0));
        assert_eq!(height(page_preview(1)), text + 10.0 + 160.0);
        assert_eq!(height(page_preview(2)), text + 10.0 + 100.0);
        assert_eq!(height(page_preview(3)), text + 10.0 + 204.0);
        let mut small = page_preview(1);
        small.image.as_mut().expect("image").width = 399;
        assert_eq!(height(small), 22.0 + 80.0);
    }

    #[test]
    fn the_stripe_takes_the_pages_color_where_it_can_be_seen() {
        let navy = Color32::from_rgb(0x0a, 0x1a, 0x3a);
        let (dark, light) = (Theme::dark().c, Theme::light().c);
        assert_eq!(stripe(Some("#0a1a3a"), &light), navy);
        for color in [Some("#0a1a3a"), Some("rot"), None] {
            assert_eq!(
                stripe(color, &dark),
                mix(dark.border, dark.accent, 0.7),
                "{color:?}"
            );
        }
    }

    /// The name a picture or play card shows; the host stands in when the
    /// link gives none (`linkFileName` on the web decides the same).
    #[test]
    fn the_file_name_of_a_link() {
        assert_eq!(
            link_file_name("https://a.example/m/Mein%20Clip%20%C3%BC.mp4?x=1").as_deref(),
            Some("Mein Clip ü.mp4")
        );
        assert_eq!(
            link_file_name("https://a.example/a/b/").as_deref(),
            Some("b")
        );
        assert_eq!(link_file_name("https://a.example/"), None);
        // A broken escape, escapes that are no UTF-8, only blanks.
        assert_eq!(link_file_name("https://a.example/100%.png"), None);
        assert_eq!(link_file_name("https://a.example/%E0%A4%A"), None);
        assert_eq!(link_file_name("https://a.example/%20"), None);
    }

    #[test]
    fn a_picture_link_is_drawn_in_the_box_of_an_attachment() {
        let url = "https://pics.example/foto.png";
        let ctx = egui::Context::default();
        let mut height = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::fonts::install(ui.ctx());
            height = layout_previews(
                ui,
                Uuid::nil(),
                &[picture_preview(url, false)],
                600.0,
                false,
            )
            .map(|p| p.height);
        });
        output.textures_delta.clear();
        // 1200×630 in the single picture's box: 400×210.
        let height = height.expect("laid out");
        assert!((height - 210.0).abs() < 0.5, "{height}");

        let origin = crate::images::tests::serve(vec![("/api/previews/x/y", small_png())]);
        let (mut harness, images, clicked) =
            preview_harness(vec![picture_preview(url, false)], &origin);
        settle(&mut harness, &images);
        assert!(harness.query_by_label("pics.example").is_none());
        harness.get_by_label("foto.png vergrößern").click();
        harness.run_steps(2);
        match clicked.lock().take() {
            Some(MediaAction::Open(view)) => {
                let picture = view.current().expect("a picture");
                assert_eq!(picture.url, "/api/previews/x/y");
                assert_eq!(picture.name, "foto.png");
            }
            _ => panic!("the picture does not open large"),
        }
    }

    #[test]
    fn an_animated_picture_is_a_toggle_not_a_lightbox() {
        let origin = crate::images::tests::serve(vec![("/api/previews/x/y", two_frames())]);
        let (mut harness, images, clicked) = preview_harness(
            vec![picture_preview("https://pics.example/katze.gif", true)],
            &origin,
        );
        settle(&mut harness, &images);
        harness.get_by_label("katze.gif, Animation").click();
        harness.run_steps(2);
        assert!(clicked.lock().is_none(), "a toggle opens nothing");
        assert!(harness.query_by_label("katze.gif vergrößern").is_none());
    }

    /// An animated picture whose frames hold more than an animation may
    /// stays still and says why.
    #[test]
    fn an_animation_too_large_to_play_says_so() {
        // 100 frames of 432×432 hold 75 MB.
        let origin = crate::images::tests::serve(vec![(
            "/api/previews/x/y",
            crate::images::tests::animated_gif(432, 432, 100),
        )]);
        let (mut harness, images, _) = preview_harness(
            vec![picture_preview("https://pics.example/lang.gif", true)],
            &origin,
        );
        settle(&mut harness, &images);
        harness.get_by_label("Animation zu groß");

        let origin = crate::images::tests::serve(vec![("/api/previews/x/y", two_frames())]);
        let (mut harness, images, _) = preview_harness(
            vec![picture_preview("https://pics.example/kurz.gif", true)],
            &origin,
        );
        settle(&mut harness, &images);
        assert!(harness.query_by_label("Animation zu groß").is_none());
    }

    #[test]
    fn reduced_motion_waits_for_hover_or_click() {
        assert!(!picture_plays(None, false, false));
        assert!(picture_plays(None, false, true));
        assert!(picture_plays(Some(true), false, false));
        assert!(!picture_plays(Some(false), true, true));
        assert!(picture_plays(None, true, false));
    }

    /// What the mouse and the keyboard do to an upload where nothing plays
    /// on its own (GEL-244).
    fn an_upload_waits_to_be_started(stop: impl Fn(&egui::Context)) {
        let of = Uuid::from_u128(1);
        let origin = serve_attachment(of, two_frames());
        let att = Attachment {
            animated: true,
            thumbnail: true,
            width: Some(300),
            height: Some(200),
            ..attachment(1, "katze.gif", "image/gif")
        };
        let (mut harness, images) = served_harness(vec![att], None, &origin);
        stop(&harness.ctx);
        settle(&mut harness, &images);
        let name = "katze.gif, Animation";
        let plays = |h: &egui_kittest::Harness<'_>| {
            let node = h.get_by_label(name).accesskit_node();
            node.toggled() == Some(egui::accesskit::Toggled::True)
        };
        assert!(!plays(&harness), "at rest");

        let picture = harness.get_by_label("katze.gif vergrößern").rect();
        harness.hover_at(picture.left_top() + vec2(30.0, 30.0));
        harness.run_steps(2);
        assert!(plays(&harness), "under the pointer");
        harness.hover_at(pos2(690.0, 490.0));
        harness.run_steps(2);
        assert!(!plays(&harness), "the pointer left");

        harness.key_press(egui::Key::Tab);
        harness.run_steps(3);
        assert!(plays(&harness), "with the keyboard on it");

        // As the button says: pressed while it plays, it stops for good.
        let button = harness.get_by_label(name).rect().center();
        for playing in [false, true] {
            crate::app::testkit::press_at(&mut harness, button);
            harness.run_steps(2);
            assert_eq!(plays(&harness), playing);
            harness.hover_at(pos2(690.0, 490.0));
            harness.run_steps(2);
            assert_eq!(plays(&harness), playing, "stays as chosen");
        }
    }

    #[test]
    fn an_upload_waits_with_autoplay_off() {
        an_upload_waits_to_be_started(|ctx| {
            crate::screens::settings::messages::show(
                ctx,
                gelabber_client::DisplaySettings {
                    autoplay_gifs: false,
                    ..Default::default()
                },
            );
        });
    }

    #[test]
    fn an_upload_waits_under_reduced_motion() {
        use crate::screens::settings::prefs::{self, Motion};
        let _config = crate::platform::paths::testing::TempConfig::new("upload-motion");
        an_upload_waits_to_be_started(|ctx| prefs::update(ctx, |p| p.motion = Motion::Reduce));
    }

    #[test]
    fn a_picture_that_did_not_load_shows_its_address() {
        let url = "https://pics.example/foto.png";
        let (mut harness, images, clicked) =
            preview_harness(vec![picture_preview(url, false)], "http://127.0.0.1:9");
        settle(&mut harness, &images);
        harness.get_by_label(url).click();
        harness.run_steps(2);
        match clicked.lock().take() {
            Some(MediaAction::External(link)) => assert_eq!(link, url),
            _ => panic!("the address does not open the link"),
        }
    }

    #[test]
    fn a_media_link_says_where_it_loads_from_and_opens_the_browser() {
        let url = "https://media.example/clip.mp4";
        for (kind, button) in [
            (PreviewKind::Video, "Video abspielen"),
            (PreviewKind::Audio, "Audio abspielen"),
        ] {
            let media = LinkPreview {
                title: Some("clip.mp4".into()),
                ..link_preview(url, kind)
            };
            let (mut harness, images, clicked) = preview_harness(vec![media], "http://127.0.0.1:9");
            settle(&mut harness, &images);
            harness.get_by_label("media.example");
            harness.get_by_label("clip.mp4");
            harness.get_by_label("Lädt von media.example");
            harness.get_by_label(button).click();
            harness.run_steps(2);
            match clicked.lock().take() {
                Some(MediaAction::External(link)) => assert_eq!(link, url),
                _ => panic!("{button} does not open the browser"),
            }
        }
    }

    #[test]
    fn a_picture_that_did_not_load_says_so() {
        let (mut harness, images) = harness(vec![attachment(1, "banner.png", "image/png")], None);
        settle(&mut harness, &images);
        harness.get_by_label("Bild nicht geladen.");
        harness.get_by_label("Herunterladen");
        // "Erneut laden" asks again; here it fails again, a failure of its own.
        let url = attachment_url(Uuid::from_u128(1));
        let first = images.failed_at(&url);
        assert!(first.is_some());
        harness.get_by_label("Erneut laden").click();
        crate::app::testkit::eventually("the picture to fail again", || {
            harness.step();
            images.failed_at(&url).is_some_and(|at| Some(at) != first)
        });
        harness.run_steps(2);
        harness.get_by_label("Bild nicht geladen.");
        images.retry(&url);
        assert!(matches!(
            images.get(&harness.ctx, &url),
            ImageState::Loading
        ));
    }

    /// A picture over the decoder's limit says so and points to the
    /// download, in German and in English.
    #[test]
    fn a_picture_too_large_to_show_says_so() {
        let origin = crate::images::tests::serve(vec![(
            "/api/attachments/00000000-0000-0000-0000-000000000001",
            crate::images::tests::png_header(8000, 8000),
        )]);
        let (mut harness, images) = served_harness(
            vec![attachment(1, "riesig.png", "image/png")],
            None,
            &origin,
        );
        settle(&mut harness, &images);
        harness.get_by_label("Zu groß für die Vorschau. Lade es herunter.");
        harness.get_by_label("Herunterladen");
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        harness.run_steps(2);
        harness.get_by_label("Too large to preview. Download it.");
    }

    #[test]
    fn files_on_their_way_show_their_upload_state() {
        let files = vec![
            attachment(0, "a.pdf", "application/pdf"),
            attachment(0, "b.pdf", "application/pdf"),
            attachment(0, "c.png", "image/png"),
        ];
        let uploads = vec![
            UploadState::Uploading { percent: 40 },
            UploadState::Waiting,
            UploadState::Waiting,
        ];
        let (mut harness, images) = harness(files, Some(uploads));
        settle(&mut harness, &images);
        harness.get_by_label("Wird hochgeladen … 40 %");
        let file = harness.get_by_label("a.pdf 2 KB").rect();
        let bar = bar(&harness);
        assert_eq!(
            (bar.left(), bar.bottom()),
            (file.left() + 1.0, file.bottom() - 1.0)
        );
        assert!(
            (bar.width() - (file.width() - 2.0) * 0.4).abs() < 0.5,
            "{bar:?}"
        );
        assert_eq!(harness.query_all_by_label("Wartet").count(), 2);
        // A picture still uploading is no failed picture.
        assert!(harness.query_by_label("Bild nicht geladen.").is_none());
        assert_eq!(upload_text(UploadState::Done), None);
    }

    /// The painted progress bar: the only accent strip 3px high.
    fn bar(harness: &egui_kittest::Harness<'_>) -> Rect {
        let accent = Theme::dark().c.accent;
        let bars: Vec<Rect> = harness
            .output()
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == accent))
            .map(|s| s.clip_rect)
            .filter(|r| (r.height() - 3.0).abs() < 0.01)
            .collect();
        assert_eq!(bars.len(), 1, "{bars:?}");
        bars[0]
    }

    /// GEL-307: over a picture, also a tile of several, the state has the
    /// picture's width, and its bar the share that is up.
    #[test]
    fn a_picture_going_up_shows_its_percents_and_a_bar() {
        for count in [1, 3] {
            let files = (0..count)
                .map(|n| attachment(0, &format!("{n}.png"), "image/png"))
                .collect();
            let mut uploads = vec![UploadState::Done; count];
            uploads[count - 1] = UploadState::Uploading { percent: 75 };
            let (mut harness, images) = harness(files, Some(uploads));
            settle(&mut harness, &images);
            let picture = harness
                .get_by_label(&format!("{}.png vergrößern", count - 1))
                .rect();
            harness.get_by_label("Wird hochgeladen … 75 %");
            let bar = bar(&harness);
            assert_eq!(bar.left(), picture.left() + 6.0);
            assert!(
                (bar.width() - (picture.width() - 12.0) * 0.75).abs() < 0.5,
                "{bar:?}"
            );
            assert_eq!(bar.bottom(), picture.bottom() - 6.0);
            assert_eq!(
                harness
                    .query_all_by_label_contains("Wird hochgeladen")
                    .count(),
                1
            );
        }
    }

    /// GEL-305: a file of any type may be a program, so the end of its name
    /// must show however long it is.
    #[test]
    fn a_long_name_wraps_and_shows_its_extension() {
        let long = format!("{}.pdf.exe", "Rechnung".repeat(20));
        let files = vec![
            attachment(1, "a.exe", "application/octet-stream"),
            attachment(2, &long, "application/octet-stream"),
        ];
        let (mut harness, images) = harness(files, None);
        settle(&mut harness, &images);
        let short = harness.get_by_label("a.exe 2 KB").rect();
        let row = harness.get_by_label(&format!("{long} 2 KB")).rect();
        assert_eq!(short.height(), FILE_H);
        assert!(row.height() > FILE_H, "{row:?}");
        assert!(row.width() <= 600.0, "{row:?}");
    }

    #[test]
    fn a_download_comes_through_the_session_into_a_file() {
        let id = Uuid::from_u128(5);
        let path: &'static str =
            Box::leak(format!("{}?download=1", attachment_url(id)).into_boxed_str());
        let origin = crate::images::tests::serve(vec![(path, b"%PDF-1.7".to_vec())]);
        let client = gelabber_client::Client::new(&origin).expect("client");
        let dir = std::env::temp_dir().join(format!("gelabber-download-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let ctx = egui::Context::default();
        crate::platform::files::set_choosers(
            &ctx,
            crate::platform::files::Choosers {
                bus: None,
                portal: false,
                native: false,
                osascript: String::new(),
                zenity: String::new(),
                kdialog: String::new(),
                downloads: Some(dir.clone()),
                start: None,
            },
        );
        let att = attachment(5, "../Rechnung?.pdf", "application/pdf");
        let MediaAction::Download { url, name } = MediaAction::download(&att) else {
            panic!("a download");
        };
        download(&ctx, &client, &url, &name);
        let saved = dir.join("_Rechnung_.pdf");
        crate::app::testkit::eventually("the download", || saved.exists());
        assert_eq!(std::fs::read(&saved).expect("saved"), b"%PDF-1.7");
        let _ = std::fs::remove_dir_all(&dir);
        // A refused fetch says so.
        download(&ctx, &client, "/api/attachments/gone?download=1", "x.pdf");
        let mut errors = Vec::new();
        crate::app::testkit::eventually("the refusal", || {
            errors = take_download_errors(&ctx);
            !errors.is_empty()
        });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("Datei nicht heruntergeladen."));
    }

    /// Lays out `attachments` once, on the first frame: nothing has loaded.
    fn first_layout(attachments: &[Attachment]) -> Media {
        let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
        let images = Images::new(client);
        let ctx = egui::Context::default();
        let mut out = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            out = layout(
                ui,
                &images,
                player::tests::no_call(),
                attachments,
                600.0,
                Around::default(),
            );
        });
        output.textures_delta.clear();
        out.expect("laid out")
    }

    fn photo(id: u128) -> Attachment {
        Attachment {
            width: Some(4000),
            height: Some(3000),
            thumbnail: true,
            ..attachment(id, &format!("p{id}.jpg"), "image/jpeg")
        }
    }

    const REVEAL: &str = "Spoiler anzeigen";

    fn spoiler(of: Attachment) -> Attachment {
        Attachment {
            spoiler: true,
            ..of
        }
    }

    /// Nothing names a spoiler file before its click, and a click
    /// reveals only that file (GEL-112).
    #[test]
    fn a_spoiler_file_says_nothing_until_its_click() {
        let files = vec![
            spoiler(photo(1)),
            spoiler(attachment(2, "Ende.pdf", "application/pdf")),
            attachment(3, "Plan.pdf", "application/pdf"),
        ];
        let (mut harness, _) = harness(files, None);
        harness.run_steps(2);
        assert_eq!(harness.query_all_by_label(REVEAL).count(), 2);
        assert!(harness.query_by_label_contains("p1.jpg").is_none());
        assert!(harness.query_by_label_contains("Ende.pdf").is_none());
        assert!(harness.query_by_label_contains("Plan.pdf").is_some());
        let of_file = harness.query_all_by_label(REVEAL).last();
        of_file.expect("the file's cover").click();
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("Ende.pdf").is_some());
        harness.get_by_label(REVEAL).click();
        harness.run_steps(3);
        assert!(harness.query_by_label(REVEAL).is_none());
    }

    /// The viewer steps past a covered picture; the tile with "+N" stands
    /// for every picture past it and reveals them all.
    #[test]
    fn the_viewer_leaves_out_covered_pictures() {
        let mut photos: Vec<Attachment> = (1..=8).map(photo).collect();
        photos[1].spoiler = true;
        photos[7].spoiler = true;
        let media = first_layout(&photos);
        let Piece::Grid { cells, gallery, .. } = &media.pieces[0].1 else {
            panic!("a mosaic");
        };
        let covers: Vec<usize> = cells.iter().map(|cell| cell.covers.len()).collect();
        assert_eq!(covers, [0, 1, 0, 0, 0, 1]);
        let names: Vec<&str> = gallery.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["p1.jpg", "p3.jpg", "p4.jpg", "p5.jpg", "p6.jpg", "p7.jpg"]
        );

        let (mut harness, _) = harness(photos, None);
        harness.run_steps(2);
        assert_eq!(harness.query_all_by_label(REVEAL).count(), 2);
        let last = harness.query_all_by_label(REVEAL).last();
        last.expect("the last tile's cover").click();
        harness.run_steps(3);
        assert_eq!(harness.query_all_by_label(REVEAL).count(), 1);
    }

    /// The card of a link in a spoiler shows nothing of the page until it is
    /// revealed, and can be removed before.
    #[test]
    fn the_card_of_a_link_in_a_spoiler_is_covered() {
        let preview = LinkPreview {
            title: Some("Das Ende".into()),
            spoiler: true,
            ..link_preview("https://example.com/ende", PreviewKind::Page)
        };
        let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
        let images = Images::new(client);
        let message = Uuid::from_u128(7);
        let removed = std::rc::Rc::new(std::cell::Cell::new(false));
        let asked = removed.clone();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            crate::theme::set(ui.ctx(), Theme::dark());
            let cards = layout_previews(ui, message, std::slice::from_ref(&preview), 600.0, false)
                .expect("a card");
            let id = egui::Id::unique("cards");
            let at = pos2(10.0, 10.0);
            let action = cards.paint(ui, &images, at, id, Some(message), &mut None);
            if matches!(action, Some(MediaAction::RemovePreviews(of)) if of == message) {
                asked.set(true);
            }
        });
        harness.run_steps(2);
        assert!(harness.query_by_label_contains("Das Ende").is_none());
        harness.get_by_label(texts::preview_remove()).click();
        harness.run_steps(2);
        assert!(removed.get());
        harness.get_by_label(REVEAL).click();
        harness.run_steps(3);
        assert!(harness.query_by_label(REVEAL).is_none());
        assert!(harness.query_by_label_contains("Das Ende").is_some());
    }

    #[test]
    fn several_pictures_make_a_mosaic_known_before_they_load() {
        let photos: Vec<Attachment> = (1..=8).map(photo).collect();
        let media = first_layout(&photos);
        assert!(
            (media.height - 400.0 * 2.0 / 3.0).abs() < 0.01,
            "{}",
            media.height
        );
        let Piece::Grid {
            cells,
            more,
            gallery,
        } = &media.pieces[0].1
        else {
            panic!("a mosaic");
        };
        assert_eq!((cells.len(), *more, gallery.len()), (6, 2, 8));
        assert_eq!(
            cells[0].url,
            format!("{}?size=400", attachment_url(photos[0].id))
        );
        assert_eq!(gallery[7].url, attachment_url(photos[7].id));
        assert_eq!(
            gallery[7].preview.as_deref(),
            Some(format!("{}?size=800", attachment_url(photos[7].id)).as_str())
        );
        assert_eq!(gallery_index(gallery, &photos[4]), 4);
    }

    #[test]
    fn one_picture_takes_the_server_s_size_at_once() {
        let media = first_layout(&[photo(1)]);
        let Piece::Image {
            size,
            cropped,
            url,
            gallery,
            ..
        } = &media.pieces[0].1
        else {
            panic!("a picture");
        };
        assert_eq!((*size, *cropped), (vec2(400.0, 300.0), false));
        assert!(url.ends_with("?size=400"), "{url}");
        assert_eq!(gallery.len(), 1);
        // A panorama is cut to 3:1.
        let wide = Attachment {
            width: Some(9000),
            height: Some(1000),
            ..photo(2)
        };
        let media = first_layout(&[wide]);
        let Piece::Image { size, cropped, .. } = &media.pieces[0].1 else {
            panic!("a picture");
        };
        assert!((size.y - 400.0 / 3.0).abs() < 0.01 && *cropped, "{size:?}");
    }

    #[test]
    fn a_picture_reads_its_alt_text_and_shows_alt() {
        // Still on its way up (no server to fail against here).
        let described = Attachment {
            description: Some("Ein Hund am Strand".into()),
            ..photo(0)
        };
        let (mut harness, _images) = harness(vec![described], None);
        harness.step();
        harness.get_by_label("Ein Hund am Strand vergrößern");
        harness.get_by_label("Alt-Text anzeigen");
        let (mut harness, _images) = self::harness(vec![photo(0)], None);
        harness.step();
        harness.get_by_label("p0.jpg vergrößern");
        assert!(harness.query_by_label_contains("Alt-Text").is_none());
    }

    #[test]
    fn the_lightbox_carries_the_alt_text() {
        let described = Attachment {
            description: Some("Sonnenuntergang".into()),
            ..photo(3)
        };
        let media = first_layout(&[described]);
        let Piece::Image { gallery, .. } = &media.pieces[0].1 else {
            panic!("a picture");
        };
        assert_eq!(gallery[0].alt.as_deref(), Some("Sonnenuntergang"));
    }

    #[test]
    fn the_lightbox_steps_round_and_fits_each_picture() {
        let items: Vec<Picture> = (0..3)
            .map(|i| Picture {
                url: format!("/p{i}"),
                preview: None,
                name: format!("p{i}"),
                size: None,
                alt: None,
            })
            .collect();
        let mut view = Lightbox::new(items, 7);
        assert_eq!(view.index, 2);
        view.zoom = 3.0;
        view.pan = vec2(10.0, 0.0);
        view.step(1);
        assert_eq!((view.index, view.zoom, view.pan), (0, 1.0, Vec2::ZERO));
        view.step(-1);
        assert_eq!(view.current().map(|p| p.name.as_str()), Some("p2"));
        let mut one = Lightbox::single("/x".into(), String::new());
        one.step(1);
        assert_eq!(one.index, 0);
    }

    /// The viewer's keys, as the shortcut sheet names them (GEL-206).
    #[test]
    fn the_sheets_keys_work_the_viewer() {
        use crate::images::tests::{animated_gif, serve};
        use crate::screens::shell::overlays::shortcut_sheet::{Row, keys_of};
        let paths = ["/p0", "/p1", "/p2"];
        let origin = serve(paths.map(|p| (p, animated_gif(64, 64, 2))).to_vec());
        let images = Images::new(gelabber_client::Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let picture = |path: &str| Picture {
            url: path.into(),
            preview: None,
            name: path.into(),
            size: None,
            alt: None,
        };
        let mut view = Lightbox::new(paths.map(picture).to_vec(), 0);
        let mut press = |row, n: usize| {
            let (modifiers, on) = keys_of(row);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                events: vec![egui::Event::Key {
                    key: on[n],
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let mut action = None;
            let mut output = ctx.run_ui(input, |ui| {
                action = action.or(lightbox(ui.ctx(), &images, &mut view, None));
            });
            output.textures_delta.clear();
            (view.index, view.zoom, action)
        };
        assert_eq!(press(Row::Picture, 1).0, 1);
        assert_eq!(press(Row::Picture, 0).0, 0);
        let mut larger = 1.0;
        crate::app::testkit::eventually("the picture to zoom", || {
            larger = press(Row::PictureZoom, 0).1;
            larger > 1.0
        });
        assert!(press(Row::PictureZoom, 1).1 < larger);
        press(Row::PictureZoom, 0);
        assert_eq!(press(Row::PictureWhole, 0), (0, 1.0, None));
        assert_eq!(press(Row::PictureClose, 0).2, Some(ViewerAction::Close));
    }

    /// GEL-330: the largest animation the server takes as an avatar plays
    /// in the viewer, not marked as too large.
    #[test]
    fn the_viewer_plays_the_largest_animated_avatar() {
        use crate::images::tests::{animated_gif, serve};
        let origin = serve(vec![("/largest.gif", animated_gif(512, 512, 200))]);
        let images = Images::new(gelabber_client::Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let mut view = Lightbox::animated_avatar("/largest.gif".into(), "Ada".into());
        // The textures the viewer paints at `time`.
        let mut shown = |time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                lightbox(ui.ctx(), &images, &mut view, None);
            });
            output.textures_delta.clear();
            let mut painted = output.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Rect(r) => r.brush.map(|b| b.fill_texture_id),
                _ => None,
            });
            painted.next_back()
        };
        let mut first = None;
        crate::app::testkit::eventually("the avatar", || {
            first = shown(0.0);
            first.is_some()
        });
        assert!(!images.capped("/largest.gif", Fit::Avatar));
        // 10 s per frame.
        let second = shown(11.0);
        assert!(second.is_some() && second != first, "the second frame");
    }

    #[test]
    fn sizes() {
        assert_eq!(format_size(1536 * 1024), "1,5 MB");
        assert_eq!(format_size(100), "1 KB");
        assert_eq!(format_size(12 * 1024 + 300), "12 KB");
        assert_eq!(format_size(2000 * 1024 * 1024), "2000,0 MB");
        {
            let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            assert_eq!(format_size(1536 * 1024), "1.5 MB");
            assert_eq!(format_size(2000 * 1024 * 1024), "2000.0 MB");
        }
        // The server's size wins; unknown is a 400×300 box (#574).
        let (b, cropped) = image_box(Some(vec2(1920.0, 1080.0)), 656.0);
        assert!(
            (b.x - 400.0).abs() < 0.01 && (b.y - 225.0).abs() < 0.01 && !cropped,
            "{b:?}"
        );
        assert_eq!(image_box(None, 656.0), (vec2(400.0, 300.0), false));
        assert_eq!(image_box(None, 250.0), (vec2(250.0, 300.0), false));
    }

    /// A revealed picture clears up: the blur over it goes off frame by
    /// frame, under reduced motion at once.
    #[test]
    fn a_revealed_picture_clears_up() {
        use crate::screens::settings::prefs::{self, Motion};
        for motion in [Motion::Full, Motion::Reduce] {
            let id = Uuid::from_u128(1);
            let path: &'static str = Box::leak(attachment_url(id).into_boxed_str());
            let still: &'static str = Box::leak(format!("{path}?size=400").into_boxed_str());
            let picture = crate::images::tests::png(400, 300);
            let origin = crate::images::tests::serve(vec![(still, picture)]);
            let (mut h, images) = served_harness(vec![spoiler(photo(1))], None, &origin);
            prefs::update(&h.ctx, |p| p.motion = motion);
            settle(&mut h, &images);
            // The blur's opacity where it stands.
            let blur = |h: &egui_kittest::Harness<'_>| {
                let manager = h.ctx.tex_manager();
                let manager = manager.read();
                let mut shapes = h.output().shapes.iter();
                shapes.find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => {
                        let name = &manager.meta(r.brush.as_ref()?.fill_texture_id)?.name;
                        name.ends_with("@blurred").then_some(r.fill.a())
                    }
                    _ => None,
                })
            };
            assert_eq!(blur(&h), Some(255));
            h.get_by_label(REVEAL).click();
            h.step();
            crate::app::testkit::eventually("the picture", || {
                h.step();
                blur(&h) != Some(255)
            });
            let mut seen: Vec<u8> = Vec::new();
            for _ in 0..20 {
                seen.extend(blur(&h));
                h.step();
            }
            assert_eq!(blur(&h), None);
            match motion {
                Motion::Reduce => assert!(seen.is_empty(), "{seen:?}"),
                _ => {
                    assert!(seen.len() >= 3, "{seen:?}");
                    assert!(seen.is_sorted_by(|a, b| a >= b), "{seen:?}");
                }
            }
        }
    }

    /// GEL-1056: an original on screen in place of a thumbnail that does not
    /// come is in use, however long that takes.
    #[test]
    fn an_original_standing_in_is_not_dropped() {
        let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
        let images = Images::new(client);
        let ctx = egui::Context::default();
        let att = photo(1);
        let original = attachment_url(att.id);
        images.put(&ctx, &original, [800, 600]);
        let thumbnail = format!("{original}?size=800");
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(500.0, 375.0));
        for _ in 0..5 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                paint_image(ui, &images, &att, &thumbnail, (rect, RADIUS), false, false);
            });
            output.textures_delta.clear();
        }
        let later = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        images.drop_unseen(&ctx, false, later);
        assert!(images.peek(&original, Fit::Full).is_some());
    }

    /// A page's card and a picture's card show the picture the server kept.
    #[test]
    fn preview_cards_show_their_picture() {
        for (preview, url) in [
            (page_preview(1), "/api/previews/x/0"),
            (
                picture_preview("https://a.example/b.png", false),
                "/api/previews/x/y",
            ),
        ] {
            let at = crate::images::tests::drawn_picture(url, |ui, images| {
                let one = std::slice::from_ref(&preview);
                let laid = layout_previews(ui, Uuid::nil(), one, 500.0, false).expect("a card");
                let id = egui::Id::unique("card");
                laid.paint(ui, images, pos2(10.0, 10.0), id, None, &mut None);
            });
            assert!(at.width() > 200.0, "{at:?}");
        }
    }
}
