//! Groups of friends (GEL-311): created from "Neue Nachricht", renamed,
//! joined and left by any member. Each change reaches every member's
//! sockets as the frame `group`, which reads the group again.

use uuid::Uuid;

use crate::Client;
use crate::models::Conversation;

impl Client {
    /// Whether the server knows groups; a v0.27 server does not, and
    /// "Neue Nachricht" picks one person then (remove in v0.29).
    pub fn knows_groups(&self) -> bool {
        self.http()
            .server_version()
            .is_none_or(|v| crate::version::at_least(&v, 0, 28))
    }

    /// "Gruppe erstellen" with 2 to 9 friends; `name` empty is none. The
    /// group goes into the list and [`crate::State::created_group`] names
    /// it. Op key `group_create`, whose failure the dialog shows.
    pub fn create_group(&self, users: Vec<Uuid>, name: String) {
        self.write(|s| s.created_group = None);
        let http = self.http().clone();
        self.run(
            "group_create",
            async move {
                let name = Some(name.trim()).filter(|n| !n.is_empty());
                http.create_group(&users, name).await
            },
            move |s, group| {
                s.created_group = Some(group.id);
                s.put_dm(group);
            },
        );
    }

    /// The group [`Self::create_group`] created, once.
    pub fn take_created_group(&self) -> Option<Uuid> {
        self.write(|s| s.created_group.take())
    }

    /// Names the group, or with an empty `name` removes its name. Op key
    /// `group_rename:<id>`, whose failure the dialog shows.
    pub fn rename_group(&self, group: Uuid, name: String) {
        let http = self.http().clone();
        self.run(
            format!("group_rename:{group}"),
            async move {
                let name = Some(name.trim()).filter(|n| !n.is_empty());
                http.rename_group(group, name).await
            },
            |s, group| s.put_dm(group),
        );
    }

    /// Adds friends who are not members yet. Op key `group_add:<id>`,
    /// whose failure the dialog shows.
    pub fn add_to_group(&self, group: Uuid, users: Vec<Uuid>) {
        let http = self.http().clone();
        self.run(
            format!("group_add:{group}"),
            async move { http.add_group_members(group, &users).await },
            |s, group| s.put_dm(group),
        );
    }

    /// Leaves the group; it leaves the list once the server agrees. Op key
    /// `group_leave:<id>`, whose failure is a toast.
    pub fn leave_group(&self, group: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("group_leave:{group}"),
            async move { http.leave_group(group).await },
            move |s, ()| {
                s.take_dm(group);
            },
        );
    }

    /// The frame `group`: reads the group again. Gone (404), the user is
    /// no longer a member: it leaves the list, and its page, which reads
    /// the failure of `dm_load:<id>`, goes back to the list.
    pub(crate) fn group_changed(&self, channel: Uuid) {
        let this = self.clone();
        let epoch = self.epoch();
        self.spawn(async move {
            match this.http().dm(channel).await {
                Ok(Conversation::Group(group)) => {
                    this.write_in(epoch, |s| s.put_dm(group));
                    this.sync_topics();
                }
                Ok(Conversation::Dm(_)) => {}
                Err(error) if error.is_gone() => {
                    let shown = this.write_in(epoch, |s| {
                        s.take_dm(channel);
                        s.view.channel == Some(channel)
                    });
                    if shown == Some(true) {
                        this.fail_op(&format!("dm_load:{channel}"), error);
                    }
                }
                // Not answered: the next recovery reads the list.
                Err(_) => {}
            }
        });
    }
}
