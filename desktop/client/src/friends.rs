//! Friends, friend codes and message requests (#563, web/src/friends/
//! queries.ts). Every change on any device arrives as an account frame:
//! `fr` reloads the friend list, `mr` the incoming message requests.

use std::collections::HashSet;

use uuid::Uuid;

use crate::Client;
use crate::api::FriendTarget;
use crate::models::{FriendAnswer, RequestEvent, RequestNotice};
use crate::store::{Declined, Notice, RequestKind};

/// A friend action on someone, with its op key `friend_<kind>:{user}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FriendAction {
    Accept,
    Decline,
    Withdraw,
    Remove,
}

impl FriendAction {
    fn key(self) -> &'static str {
        match self {
            Self::Accept => "friend_accept",
            Self::Decline => "friend_decline",
            Self::Withdraw => "friend_withdraw",
            Self::Remove => "friend_remove",
        }
    }

    /// The op key of this action on `user`, for a button's pending state.
    pub fn op(self, user: Uuid) -> String {
        format!("{}:{user}", self.key())
    }
}

impl Client {
    /// `GET /api/friends`. Op key `friends`. The loaded profiles are read
    /// again with it: whether one offers "Nachricht senden" and "Freund
    /// hinzufügen" follows friendships and blocks (GEL-320).
    pub fn load_friends(&self) {
        let http = self.http().clone();
        self.run("friends", async move { http.friends().await }, |s, list| {
            s.friends = Some(list)
        });
        let loaded: HashSet<Uuid> =
            self.with_state(|s| s.profiles.keys().map(|(user, _)| *user).collect());
        for user in loaded {
            self.reread_profile(user);
        }
    }

    /// `fr`: the friend list is read again; with `n` someone asked the
    /// account or accepted its request, to be announced (GEL-242).
    pub(crate) fn friends_changed(&self, notice: Option<RequestNotice>) {
        if let Some(n) = notice {
            self.write(|s| s.request_arrive(n.k, RequestKind::Friend, n.u));
        }
        self.load_friends();
    }

    /// `mr`: the message requests are read again; with `n` someone's first
    /// message asks the account, or someone accepted its request, to be
    /// announced (GEL-242). An accepted one is an ordinary DM now: the DM
    /// list follows, so its request bar goes.
    pub(crate) fn dm_requests_changed(&self, notice: Option<RequestNotice>) {
        let accepted = notice
            .as_ref()
            .is_some_and(|n| n.k == RequestEvent::Accepted);
        if let Some(RequestNotice {
            k,
            u,
            c: Some(channel),
        }) = notice
        {
            self.write(|s| s.request_arrive(k, RequestKind::Message { channel }, u));
        }
        self.load_dm_requests();
        if accepted {
            let this = self.clone();
            self.run(
                "dms_accepted",
                async move { this.read_dms().await },
                |s, (read, list)| s.show_dms(read, list),
            );
        }
    }

    /// `GET /api/dms/requests`. Op key `dm_requests`.
    pub fn load_dm_requests(&self) {
        let http = self.http().clone();
        self.run(
            "dm_requests",
            async move { http.dm_requests().await },
            |s, list| s.dm_requests = Some(list),
        );
    }

    /// `GET /api/me/friend-code`. Op key `friend_code`.
    pub fn load_friend_code(&self) {
        let http = self.http().clone();
        self.run(
            "friend_code",
            async move { http.friend_code().await },
            |s, code| s.friend_code = Some(code.code),
        );
    }

    /// `POST /api/me/friend-code`. Op key `friend_code_new`.
    pub fn regenerate_friend_code(&self) {
        let http = self.http().clone();
        self.run(
            "friend_code_new",
            async move { http.regenerate_friend_code().await },
            |s, code| s.friend_code = Some(code.code),
        );
    }

    /// Sends a friend request by profile, code or username. Op key `friend_send`;
    /// the toast names the person, or says they are friends now when they
    /// had asked already.
    pub fn send_friend_request(&self, target: FriendTarget) {
        let op = self.begin("friend_send");
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let answer: Option<FriendAnswer> = this.op(&op, http.send_friend_request(target)).await;
            if let Some(answer) = answer {
                this.notify(Notice::Info(if answer.status == "friends" {
                    gelabber_i18n::friends::add_friends(&answer.peer.name)
                } else {
                    gelabber_i18n::friends::add_sent(&answer.peer.name)
                }));
            }
            this.load_friends();
        });
    }

    /// Accepts, declines, withdraws or ends a friendship with `user`; the
    /// list is read again either way, as the web does.
    pub fn friend_action(&self, action: FriendAction, user: Uuid) {
        let op = self.begin(action.op(user));
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            match action {
                FriendAction::Accept => this.op(&op, http.accept_friend(user)).await,
                FriendAction::Decline => this.op(&op, http.decline_friend(user)).await,
                FriendAction::Withdraw => this.op(&op, http.withdraw_friend(user)).await,
                FriendAction::Remove => this.op(&op, http.remove_friend(user)).await,
            };
            this.load_friends();
        });
    }

    /// Accepts a message request: it becomes an ordinary DM in the list.
    /// Op key `dm_accept:{channel}`.
    pub fn accept_dm_request(&self, channel: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("dm_accept:{channel}"),
            async move { http.accept_dm_request(channel).await },
            move |s, dm| {
                if let Some(list) = &mut s.dm_requests {
                    list.retain(|d| d.id != channel);
                }
                s.put_dm(dm);
            },
        );
    }

    /// "Ablehnen": the request is out of sight ([`crate::State::declined`])
    /// while it can be undone; [`Self::send_decline`] or
    /// [`Self::keep_request`] ends that.
    pub fn hold_declined(&self, request: Declined) {
        self.write(|s| {
            if !s.declined.contains(&request) {
                s.declined.push(request);
            }
        });
    }

    /// "Rückgängig": the request is there again.
    pub fn keep_request(&self, request: Declined) {
        self.write(|s| s.declined.retain(|d| *d != request));
    }

    /// Declines quietly: the sender is not told. The request leaves its
    /// list; one the server did not take shows again. Op keys
    /// `friend_decline:{user}` and `dm_decline:{channel}`.
    pub fn send_decline(&self, declined: Declined) {
        let http = self.http().clone();
        let op = match declined {
            Declined::Friend(user) => FriendAction::Decline.op(user),
            Declined::Message(channel) => format!("dm_decline:{channel}"),
        };
        let op = self.begin(op);
        let this = self.clone();
        self.spawn(async move {
            let sent = match declined {
                Declined::Friend(user) => this.op(&op, http.decline_friend(user)).await,
                Declined::Message(channel) => this.op(&op, http.decline_dm_request(channel)).await,
            };
            this.write(|s| {
                if sent.is_some() {
                    s.drop_request(declined);
                }
                s.declined.retain(|d| *d != declined);
            });
        });
    }
}
