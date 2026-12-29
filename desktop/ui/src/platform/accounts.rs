//! The accounts signed in on one instance at once (GEL-281): up to
//! [`MAX`] per server origin. Which one is in use is the session's: its
//! cookie stays under the origin's own key in the keyring
//! ([`super::session`]), as before there were several, so a sign-in kept
//! from an older version goes on working. Each of the others waits under
//! [`parked_key`]. What the menus show of them (no secret) is in
//! `accounts.json`, per origin in the order they were signed in.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::session;

const FILE: &str = "accounts.json";

/// The most accounts one instance keeps signed in here, as on the web.
pub const MAX: usize = 5;

/// A signed-in account as the account menu and the sign-in page list it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

impl Account {
    /// From a `User` of the API (the session's or `/me`).
    pub fn of(user: &Value) -> Option<Self> {
        let text = |key: &str| user.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            id: text("id")?.parse().ok()?,
            name: text("name").unwrap_or_default(),
            username: text("username"),
            avatar_url: text("avatar_url"),
        })
    }
}

/// The signed-in accounts of one instance, in the order they were signed
/// in: the one in use and those waiting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Accounts(Vec<Account>);

impl Accounts {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether one more may be signed in.
    pub fn can_add(&self) -> bool {
        self.0.len() < MAX
    }

    /// All but `current`, the one in use.
    pub fn others(&self, current: Option<Uuid>) -> impl Iterator<Item = &Account> {
        self.0.iter().filter(move |a| Some(a.id) != current)
    }

    pub fn get(&self, id: Uuid) -> Option<&Account> {
        self.0.iter().find(|a| a.id == id)
    }

    /// `account` signed in, or shows itself anew (name, avatar): it keeps
    /// its place, a new one comes last. Whether anything changed.
    pub fn signed_in(&mut self, account: Account) -> bool {
        match self.0.iter_mut().find(|a| a.id == account.id) {
            Some(known) if *known == account => false,
            Some(known) => {
                *known = account;
                true
            }
            None => {
                self.0.push(account);
                true
            }
        }
    }

    /// Whether `id` was there.
    pub fn remove(&mut self, id: Uuid) -> bool {
        self.retain(|a| a.id != id)
    }

    /// Only `current` stays ("Sign out of all accounts"). Whether any went.
    pub fn keep_only(&mut self, current: Option<Uuid>) -> bool {
        self.retain(|a| Some(a.id) == current)
    }

    fn retain(&mut self, keep: impl FnMut(&Account) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(keep);
        self.0.len() != before
    }
}

/// The keyring key of a waiting account's cookie.
pub fn parked_key(origin: &str, id: Uuid) -> String {
    format!("{origin}#{id}")
}

/// The signed-in accounts of `origin`.
pub fn load(origin: &str) -> Accounts {
    readable(super::paths::read_json(FILE).get(origin)).0
}

/// The accounts of a stored list that this build can read, and whether that
/// is all of it.
fn readable(list: Option<&Value>) -> (Accounts, bool) {
    let Some(list) = list else {
        return (Accounts::default(), true);
    };
    let entries = list.as_array().map(Vec::as_slice).unwrap_or_default();
    let accounts: Vec<Account> = entries
        .iter()
        .filter_map(|entry| Account::deserialize(entry).ok())
        .collect();
    let all = list.is_array() && accounts.len() == entries.len();
    (Accounts(accounts), all)
}

/// Changes the accounts of `origin` and keeps them; returns them as they
/// are now. A file with something in it that this build cannot read is set
/// aside before the change replaces it.
pub fn update(origin: &str, change: impl FnOnce(&mut Accounts) -> bool) -> Accounts {
    let path = super::paths::file(FILE);
    let mut all: Map<String, Value> = path
        .as_deref()
        .map(super::paths::read_or_set_aside)
        .unwrap_or_default();
    let (mut accounts, read_all) = readable(all.get(origin));
    if change(&mut accounts) {
        if !read_all && let Some(path) = &path {
            super::paths::set_aside(path);
        }
        if accounts.is_empty() {
            all.remove(origin);
        } else {
            all.insert(
                origin.to_owned(),
                serde_json::to_value(&accounts).unwrap_or_default(),
            );
        }
        if let Err(e) = super::paths::write_json(FILE, &Value::Object(all), true) {
            tracing::warn!("accounts: {e}");
        }
    }
    accounts
}

/// The account `id` waits with `cookie` while another is in use.
pub fn park(origin: &str, id: Uuid, cookie: &str) {
    if let Err(e) = session::store(&parked_key(origin, id), Some(cookie)) {
        tracing::warn!("accounts: {e}");
    }
}

/// The cookie of the waiting account `id`, which no longer waits: it is
/// about to be in use, or signed out.
pub fn unpark(origin: &str, id: Uuid) -> Option<String> {
    let key = parked_key(origin, id);
    let cookie = session::stored(&key)?;
    if let Err(e) = session::store(&key, None) {
        tracing::warn!("accounts: {e}");
    }
    Some(cookie)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    const ORIGIN: &str = "https://chat.example";

    fn account(n: u128) -> Account {
        Account {
            id: Uuid::from_u128(n),
            name: format!("Konto {n}"),
            username: Some(format!("konto{n}")),
            avatar_url: None,
        }
    }

    /// Two accounts of one instance across a restart: both are listed,
    /// the one in use keeps the origin's own key (a sign-in from before
    /// GEL-281 needs no move), the other waits under its own.
    #[test]
    fn two_accounts_are_kept_and_the_one_in_use_keeps_the_origin_key() {
        let _config = TempConfig::new("accounts-two");
        session::store(ORIGIN, Some("cookie-a")).unwrap();
        update(ORIGIN, |a| a.signed_in(account(1)));
        // "Konto hinzufügen": A waits, B signs in and is in use.
        park(ORIGIN, account(1).id, "cookie-a");
        session::store(ORIGIN, Some("cookie-b")).unwrap();
        update(ORIGIN, |a| a.signed_in(account(2)));
        // Another instance's accounts stay apart.
        update("https://other.example", |a| a.signed_in(account(3)));

        let accounts = load(ORIGIN);
        assert_eq!(accounts, Accounts(vec![account(1), account(2)]));
        assert_eq!(
            accounts.others(Some(account(2).id)).collect::<Vec<_>>(),
            [&account(1)]
        );
        assert_eq!(session::stored(ORIGIN).as_deref(), Some("cookie-b"));
        assert_eq!(unpark(ORIGIN, account(1).id).as_deref(), Some("cookie-a"));
        assert_eq!(unpark(ORIGIN, account(1).id), None, "taken once");
        assert_eq!(load("https://other.example").len(), 1);
    }

    /// One entry this build cannot read (a newer version's) hides only
    /// itself, and the file as it was is still there after a change.
    #[test]
    fn an_unreadable_account_hides_only_itself_and_is_kept() {
        let config = TempConfig::new("accounts-unreadable");
        let path = config.dir.join(FILE);
        let text = serde_json::json!({ORIGIN: [{"id": 7}, account(1)]}).to_string();
        std::fs::write(&path, &text).unwrap();
        assert_eq!(load(ORIGIN), Accounts(vec![account(1)]));
        update(ORIGIN, |a| a.signed_in(account(2)));
        assert_eq!(load(ORIGIN), Accounts(vec![account(1), account(2)]));
        let aside = config.dir.join(format!("{FILE}.unreadable"));
        assert_eq!(std::fs::read_to_string(aside).unwrap(), text);
    }

    /// Signing in as an account already there replaces its entry.
    #[test]
    fn signing_in_again_replaces_the_entry() {
        let mut accounts = Accounts::default();
        assert!(accounts.signed_in(account(1)));
        assert!(accounts.signed_in(account(2)));
        assert!(!accounts.signed_in(account(1)), "nothing new");
        let renamed = Account {
            name: "Lena".into(),
            ..account(1)
        };
        assert!(accounts.signed_in(renamed.clone()));
        assert_eq!(accounts, Accounts(vec![renamed, account(2)]));
    }

    #[test]
    fn at_most_five_accounts() {
        let mut accounts = Accounts::default();
        for n in 1..MAX as u128 {
            accounts.signed_in(account(n));
            assert!(accounts.can_add());
        }
        accounts.signed_in(account(5));
        assert_eq!(accounts.len(), 5);
        assert!(!accounts.can_add());
        accounts.remove(account(3).id);
        assert!(accounts.can_add());
    }

    /// Signing out of one account keeps the others, also across a restart.
    #[test]
    fn removing_one_keeps_the_others() {
        let _config = TempConfig::new("accounts-remove");
        for n in 1..=3 {
            update(ORIGIN, |a| a.signed_in(account(n)));
        }
        update(ORIGIN, |a| a.remove(account(2).id));
        assert_eq!(load(ORIGIN), Accounts(vec![account(1), account(3)]));
        // "Von allen Konten abmelden": the one in use goes last.
        update(ORIGIN, |a| a.keep_only(Some(account(3).id)));
        assert_eq!(load(ORIGIN), Accounts(vec![account(3)]));
        update(ORIGIN, |a| a.remove(account(3).id));
        assert!(load(ORIGIN).is_empty());
    }

    #[test]
    fn an_account_reads_from_the_api_user() {
        let user = serde_json::json!({
            "id": "00000000-0000-0000-0000-000000000007", "name": "Lena",
            "username": "lena", "avatar_url": null, "email": "lena@example.test",
        });
        assert_eq!(
            Account::of(&user),
            Some(Account {
                id: Uuid::from_u128(7),
                name: "Lena".into(),
                username: Some("lena".into()),
                avatar_url: None,
            })
        );
        assert_eq!(Account::of(&Value::Null), None);
    }
}
