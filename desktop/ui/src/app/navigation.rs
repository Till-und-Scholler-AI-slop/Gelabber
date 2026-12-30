use super::is_workspace;
use crate::route::Route;
use uuid::Uuid;

/// Where the app is: a route plus the query and fragment of its href.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub route: Route,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub fragment: String,
}

impl Location {
    pub fn parse(href: &str) -> Self {
        let (rest, fragment) = href.split_once('#').unwrap_or((href, ""));
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let path = if path.is_empty() { "/" } else { path };
        let query = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (decode(k), decode(v))
            })
            .collect();
        Self {
            // With its query: `/discover` keeps its search in the route.
            route: Route::parse(rest),
            path: path.to_owned(),
            query,
            fragment: fragment.to_owned(),
        }
    }

    /// Path and query, as the web's `location.href` relative to the origin.
    pub fn href(&self) -> String {
        let mut href = self.path.clone();
        if !self.query.is_empty() {
            href.push('?');
            let parts: Vec<String> = self
                .query
                .iter()
                .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
                .collect();
            href.push_str(&parts.join("&"));
        }
        href
    }

    /// This location's query and fragment on `path`: where an old address
    /// forwards to, keeping what the link carries.
    pub fn moved_to(&self, path: &str) -> String {
        let mut href = Self {
            path: path.to_owned(),
            ..self.clone()
        }
        .href();
        if !self.fragment.is_empty() {
            href.push('#');
            href.push_str(&self.fragment);
        }
        href
    }

    pub fn query(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `?redirect=`, only when it stays inside the app (`safeRedirect`).
    pub fn redirect(&self) -> Option<String> {
        self.query("redirect").and_then(safe_redirect)
    }
}

/// `safeRedirect`: same-app paths only.
pub fn safe_redirect(value: &str) -> Option<String> {
    (value.starts_with('/') && !value.starts_with("//") && !value.starts_with("/\\"))
        .then(|| value.to_owned())
}

/// `isInviteRedirect`.
pub fn is_invite_redirect(target: Option<&str>) -> bool {
    target.is_some_and(|t| {
        t.strip_prefix("/invite/")
            .and_then(|code| code.chars().next())
            .is_some_and(|c| !matches!(c, '/' | '?' | '#'))
    })
}

/// `path?key=value` with the value encoded.
pub fn with_query(path: &str, query: &[(&str, &str)]) -> String {
    let parts: Vec<String> = query
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    if parts.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", parts.join("&"))
    }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Hex digits from the bytes: slicing the &str could split a
            // multi-byte character and panic on hrefs like `%aé`.
            b'%' if i + 2 < bytes.len() => {
                match (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi << 4 | lo);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_digit(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).map(|d| d as u8)
}

/// Where the user wanted to go while unsaved forms kept them (GEL-134).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Leaving {
    To(String),
    Back,
    Forward,
    /// The window's close button, or "Beenden" in the tray.
    CloseWindow,
    /// "Als diese Rolle ansehen", of the server settings' roles.
    Preview {
        server: Uuid,
        role: Option<Uuid>,
    },
}

/// What [`Nav::leave`] leaves to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    Preview { server: Uuid, role: Option<Uuid> },
}

/// The page's unsaved forms (GEL-134, web pages/unsavedForms.ts). While
/// they hold something, leaving waits in `wanted` for the page's question.
#[derive(Debug, Default)]
struct Unsaved {
    held: bool,
    /// The page said so in this frame: with the page, its forms go.
    told: bool,
    wanted: Option<Leaving>,
}

/// The navigation state: the current location and a back stack.
#[derive(Debug)]
pub struct Nav {
    current: Location,
    back: Vec<Location>,
    /// Entries left by going back, for Alt+→ and the mouse's forward button.
    forward: Vec<Location>,
    /// How many entries of `back` are from before a sign-in page that was
    /// replaced in place: maybe another account's.
    before_sign_in: usize,
    changed: bool,
    /// The message a link asked for (`?m=`, GEL-310) and its conversation,
    /// until the frame hands it to the chat.
    jump: Option<(Uuid, Uuid)>,
    unsaved: Unsaved,
    /// The user agreed to close the window over unsaved forms.
    close_window: bool,
    /// The part of the page the last link named (its fragment), until the
    /// page takes it: also when the address already said so.
    part: Option<String>,
}

impl Nav {
    pub fn new(href: &str) -> Self {
        let mut nav = Self {
            current: Location::parse("/"),
            back: Vec::new(),
            forward: Vec::new(),
            before_sign_in: 0,
            changed: true,
            jump: None,
            unsaved: Unsaved::default(),
            close_window: false,
            part: None,
        };
        nav.current = nav.arrive(href);
        nav
    }

    /// `href`'s location. A message link's `?m=` is taken off and kept as
    /// the request to open that message (`requestMessageJump`), so the
    /// address, the way back and the "last place" stay the conversation's.
    fn arrive(&mut self, href: &str) -> Location {
        let mut next = Location::parse(href);
        if let Some(message) = crate::route::message_in(href)
            && let Some(conversation) = next.route.conversation()
        {
            next.query.retain(|(key, _)| key != "m");
            self.jump = Some((conversation, message));
        }
        self.part = (!next.fragment.is_empty()).then(|| next.fragment.clone());
        next
    }

    /// The message a link asked for since the last call, with its
    /// conversation.
    pub fn take_jump(&mut self) -> Option<(Uuid, Uuid)> {
        self.jump.take()
    }

    /// The part of the page a link asked for since the last call.
    pub fn take_part(&mut self) -> Option<String> {
        self.part.take()
    }

    pub fn location(&self) -> &Location {
        &self.current
    }

    pub fn route(&self) -> &Route {
        &self.current.route
    }

    /// The page's word in each frame on whether its forms hold something
    /// unsaved; leaving the page then waits for [`Self::leave`].
    pub fn set_unsaved(&mut self, held: bool) {
        self.unsaved.held = held;
        self.unsaved.told = true;
    }

    /// Whether the page holds something unsaved.
    pub fn unsaved(&self) -> bool {
        self.unsaved.held
    }

    /// The user wants to leave the page, which is to ask first.
    pub fn leaving(&self) -> bool {
        self.unsaved.wanted.is_some()
    }

    /// "Abbrechen": the user stays on the page.
    pub fn stay(&mut self) {
        self.unsaved.wanted = None;
    }

    /// Goes where the user wanted to, without what is unsaved.
    pub fn leave(&mut self) -> Then {
        match std::mem::take(&mut self.unsaved).wanted {
            Some(Leaving::To(href)) => self.navigate(&href),
            Some(Leaving::Back) => {
                self.back();
            }
            Some(Leaving::Forward) => {
                self.forward();
            }
            Some(Leaving::CloseWindow) => self.close_window = true,
            Some(Leaving::Preview { server, role }) => return Then::Preview { server, role },
            None => {}
        }
        Then::Nothing
    }

    /// Once per frame, after the page: a page that is gone, or says nothing,
    /// has nothing unsaved.
    pub(super) fn settle_unsaved(&mut self) {
        if !std::mem::take(&mut self.unsaved.told) {
            self.unsaved = Unsaved::default();
        }
    }

    /// Keeps `leaving` for the page's question while it holds something
    /// unsaved.
    fn hold(&mut self, leaving: Leaving) -> bool {
        if self.unsaved.held {
            self.unsaved.wanted = Some(leaving);
        }
        self.unsaved.held
    }

    /// Whether the way to `next` leaves the page. The sign-in page follows
    /// a sign-out, which asked by itself (user_panel.rs `losses`).
    fn leaves_page(&self, next: &Location) -> bool {
        next.path != self.current.path && next.route != Route::Login
    }

    /// Closing the window: true when unsaved forms keep it open for now.
    pub(crate) fn holds_window(&mut self) -> bool {
        self.hold(Leaving::CloseWindow)
    }

    /// True once after the user agreed to close the window.
    pub(crate) fn take_close_window(&mut self) -> bool {
        std::mem::take(&mut self.close_window)
    }

    /// The preview of `server` as `role`: true when unsaved forms keep it
    /// waiting.
    pub(crate) fn holds_preview(&mut self, server: Uuid, role: Option<Uuid>) -> bool {
        self.hold(Leaving::Preview { server, role })
    }

    /// Goes to `href` (`/s/…`, `/login?redirect=…`), keeping a way back.
    pub fn navigate(&mut self, href: &str) {
        if self.leaves_page(&Location::parse(href)) && self.hold(Leaving::To(href.to_owned())) {
            return;
        }
        let next = self.arrive(href);
        if next != self.current {
            self.back.push(std::mem::replace(&mut self.current, next));
            self.forward.clear();
            self.changed = true;
        }
    }

    pub fn navigate_route(&mut self, route: &Route) {
        self.navigate(&route.path());
    }

    /// Goes to `href` in place of the current entry (`replace: true`): the
    /// app's own moves, which no unsaved form holds.
    pub fn replace(&mut self, href: &str) {
        let next = self.arrive(href);
        if next != self.current {
            if !is_workspace(&self.current.route) {
                self.before_sign_in = self.back.len();
            }
            self.current = next;
            self.changed = true;
            self.unsaved = Unsaved::default();
        }
    }

    /// This entry opened something over the page before it, or over the
    /// start page: it is taken back, and no way leads forward to it.
    pub fn step_aside(&mut self) {
        let before = (self.back.len() > self.before_sign_in)
            .then(|| self.back.pop())
            .flatten();
        self.current = before.unwrap_or_else(|| Location::parse("/"));
        self.changed = true;
        self.unsaved = Unsaved::default();
    }

    /// Back one entry; false when there is none.
    pub fn back(&mut self) -> bool {
        if self.back.last().is_some_and(|to| self.leaves_page(to)) && self.hold(Leaving::Back) {
            return true;
        }
        match self.back.pop() {
            Some(previous) => {
                self.before_sign_in = self.before_sign_in.min(self.back.len());
                self.forward
                    .push(std::mem::replace(&mut self.current, previous));
                self.changed = true;
                true
            }
            None => false,
        }
    }

    /// Forward one entry after [`Self::back`]; false when there is none.
    pub fn forward(&mut self) -> bool {
        if self.forward.last().is_some_and(|to| self.leaves_page(to)) && self.hold(Leaving::Forward)
        {
            return true;
        }
        match self.forward.pop() {
            Some(next) => {
                self.back.push(std::mem::replace(&mut self.current, next));
                self.changed = true;
                true
            }
            None => false,
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// The page before this one.
    pub fn came_from(&self) -> Option<&Route> {
        self.back[self.before_sign_in..].last().map(|l| &l.route)
    }

    /// Where settings were opened from: the newest way back that is not a
    /// settings page, if it is a place of the workspace and no older than
    /// the sign-in.
    pub fn settings_origin(&self) -> Option<String> {
        self.back[self.before_sign_in..]
            .iter()
            .rev()
            .find(|l| !matches!(l.route, Route::Settings(_) | Route::ServerSettings(_)))
            .filter(|l| {
                matches!(
                    l.route,
                    Route::Server(_)
                        | Route::Channel(_, _)
                        | Route::Whiteboard(_)
                        | Route::Dms
                        | Route::Friends
                        | Route::OperatorMessages
                        | Route::Dm(_)
                        | Route::Discover(_)
                        | Route::OwnRequests
                        | Route::Operator(_)
                )
            })
            .map(Location::href)
    }

    /// True once after every change; screens reset their state on it.
    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}
