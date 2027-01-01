//! Whether the reader writes in a server's channel, and what keeps them
//! from it (web servers/useWriting.ts). A post goes by its forum.

use gelabber_client::{
    Channel, ChannelKind, Hold, Permission, ServerDetail, State, Talk, Timestamp,
};
use uuid::Uuid;

pub(super) struct Writing {
    /// By their rights, whatever holds them back for now.
    pub writes: bool,
    /// The roles the "Schreiben" list lets write (GEL-92), when it leaves
    /// this account out although it holds `send_messages`; a voice
    /// channel's list is about speaking.
    pub only_roles: Option<Vec<String>>,
    /// One's own timeout (GEL-113), rules to accept first (GEL-160) or
    /// waiting period (GEL-157) hold back writing and reacting.
    pub on_hold: bool,
    /// What the composer says of that, where one would write otherwise.
    pub held: Option<String>,
    /// It is the rules, which the composer leads to.
    pub rules: bool,
    /// A preview of the server sends and changes nothing (GEL-110).
    pub preview: bool,
}

impl Writing {
    pub fn of(
        ctx: &egui::Context,
        s: &State,
        detail: &ServerDetail,
        channel: &Channel,
        now: Timestamp,
    ) -> Self {
        let me = s.me().map_or(Uuid::nil(), |u| u.id);
        let sends = detail.server.can(Permission::SendMessages);
        let only_roles = match detail.talks_in(channel.id, me) {
            Talk::Only(roles) if channel.kind != ChannelKind::Voice && sends => Some(roles),
            _ => None,
        };
        let writes = sends && only_roles.is_none();
        let preview = s.previewing(detail.server.id);
        let hold = crate::timeout::hold(ctx, &detail.server, now);
        let shown = hold.filter(|_| writes && !preview);
        Self {
            writes,
            only_roles,
            on_hold: hold.is_some(),
            held: shown.map(|hold| crate::timeout::sentence(hold, now)),
            rules: shown == Some(Hold::Rules),
            preview,
        }
    }

    pub fn can_write(&self) -> bool {
        self.writes && !self.preview && self.held.is_none()
    }
}
