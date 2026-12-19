//! A JSON file of the config directory with one value per account, by the
//! account's id.

use std::path::PathBuf;

use parking_lot::Mutex;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::paths;

type Accounts = Map<String, Value>;

pub struct AccountFile {
    name: &'static str,
    /// The whole file as this process last queued it, so that a queued write
    /// of one account never drops another's, and an account read again
    /// before that write landed still finds its value.
    written: Mutex<Option<(PathBuf, Accounts)>>,
}

impl AccountFile {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            written: Mutex::new(None),
        }
    }

    fn read(&self) -> Accounts {
        match paths::read_json(self.name) {
            Value::Object(all) => all,
            _ => Map::new(),
        }
    }

    /// `account`'s value; `Null` without one.
    pub fn load(&self, account: Uuid) -> Value {
        let key = account.to_string();
        let path = paths::file(self.name);
        let value = match &*self.written.lock() {
            Some((at, all)) if Some(at) == path.as_ref() => all.get(&key).cloned(),
            _ => self.read().remove(&key),
        };
        value.unwrap_or_default()
    }

    /// Queues the write of `account`'s value (`None` takes it out), off the
    /// UI thread; a failed write only loses it on restart.
    pub fn save(&self, account: Uuid, value: Option<Value>) {
        let Some(path) = paths::file(self.name) else {
            return;
        };
        let mut written = self.written.lock();
        let all = match &mut *written {
            Some((at, all)) if *at == path => all,
            slot => &mut slot.insert((path.clone(), self.read())).1,
        };
        match value {
            Some(value) => all.insert(account.to_string(), value),
            None => all.remove(&account.to_string()),
        };
        let text = serde_json::to_vec_pretty(all).unwrap_or_default();
        paths::write_latest(path, text, false);
    }
}
