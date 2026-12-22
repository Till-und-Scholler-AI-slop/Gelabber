//! Several accounts of one instance signed in at once (GEL-281): the app's
//! side of [`crate::platform::accounts`]. The account menu and the sign-in
//! page ask for a change with [`change_account`]; the app makes it on its
//! next frame, on the same client, the way a sign-in of another account
//! after a sign-out goes (`adopt_session`, `Platform::restore`): the last
//! account's data, socket and call end, its drafts stay with it.

use gelabber_client::User;
use serde_json::Value;
use uuid::Uuid;

use super::{GelabberApp, Session, SessionStatus};
use crate::platform::{accounts, session};

/// What the account menu or the sign-in page asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountChange {
    /// Use this waiting account.
    Switch(Uuid),
    /// Sign in one more: the sign-in page, with the account in use waiting.
    Add,
}

fn change_id() -> egui::Id {
    egui::Id::unique("gelabber-account-change")
}

/// Asks the app for `change`; it happens on the next frame.
pub fn change_account(ctx: &egui::Context, change: AccountChange) {
    ctx.data_mut(|d| d.insert_temp(change_id(), Some(change)));
    ctx.request_repaint();
}

/// The instance's key for its accounts, as the keeper's for its cookie.
pub fn origin(client: &gelabber_client::Client) -> String {
    client.http().base().origin().ascii_serialization()
}

fn summary(user: &User) -> accounts::Account {
    accounts::Account {
        id: user.id,
        name: user.name.clone(),
        username: Some(user.username.clone()),
        avatar_url: user.avatar_url.clone(),
    }
}

impl GelabberApp {
    /// Every frame, before the session's page: makes a change asked for,
    /// and keeps the list of accounts in step with the session.
    pub(super) fn follow_accounts(&mut self, ctx: &egui::Context) {
        let asked = ctx.data_mut(|d| d.remove_temp::<Option<AccountChange>>(change_id()));
        if let Some(change) = asked.flatten() {
            self.change_account(ctx, change);
        }
        let origin = origin(&self.client);
        if let Some(to) = self.switching {
            match self.session.status {
                SessionStatus::Unknown => return,
                SessionStatus::Authenticated(_) => self.switching = None,
                // Its session ended on the server meanwhile.
                SessionStatus::Anonymous => {
                    self.switching = None;
                    accounts::update(&origin, |a| a.remove(to));
                    self.nav.replace("/login?reason=account_gone");
                }
            }
        }
        // The session's account, as the client shows it once it knows it
        // (profile changes); a client still signing out is not asked.
        let current = self
            .session
            .user()
            .and_then(accounts::Account::of)
            .map(|session| {
                self.client
                    .with_state(|s| s.me().filter(|me| me.id == session.id).map(summary))
                    .unwrap_or(session)
            });
        let Some(current) = current else {
            // Signed out, its session expired or the account was deleted:
            // it is no longer signed in here.
            if let Some(gone) = self.recorded.take() {
                accounts::update(&origin, |a| a.remove(gone.id));
            }
            return;
        };
        if self.recorded.as_ref() == Some(&current) {
            return;
        }
        if self.recorded.as_ref().map(|a| a.id) != Some(current.id) {
            // Signed in anew as an account that waited: its old session
            // is replaced, and ends on the server too.
            if let Some(old) = accounts::unpark(&origin, current.id) {
                self.client.sign_out_sessions(vec![old]);
            }
        }
        accounts::update(&origin, |a| a.signed_in(current.clone()));
        self.recorded = Some(current);
    }

    fn change_account(&mut self, ctx: &egui::Context, change: AccountChange) {
        let origin = origin(&self.client);
        // The account in use waits for a switch back.
        if let Some(current) = self.session.user().and_then(accounts::Account::of)
            && let Some(cookie) = self.client.http().session_cookie()
        {
            accounts::park(&origin, current.id, &cookie);
        }
        self.recorded = None;
        self.call.leave();
        crate::screens::voice::window::forget(ctx);
        let cookie = match change {
            AccountChange::Switch(to) => accounts::unpark(&origin, to),
            AccountChange::Add => None,
        };
        self.client.use_session(cookie.as_deref());
        // The keeper follows the jar too; written now, a crash cannot
        // bring the last account back.
        if let Err(e) = session::store(&origin, cookie.as_deref()) {
            tracing::warn!("session: {e}");
        }
        self.workspace = None;
        self.ended = None;
        // The switch asked about them (user_panel.rs `losses`).
        self.nav.set_unsaved(false);
        match (change, cookie) {
            (AccountChange::Switch(to), Some(_)) => {
                self.switching = Some(to);
                self.session = Session::new();
                self.session.check(&self.client);
                self.nav.navigate("/");
            }
            (AccountChange::Switch(to), None) => {
                accounts::update(&origin, |a| a.remove(to));
                self.session.adopt(&Value::Null);
                self.nav.navigate("/login?reason=account_gone");
            }
            (AccountChange::Add, _) => {
                self.session.adopt(&Value::Null);
                self.nav.navigate("/login");
            }
        }
    }
}
