//! A JSON file of the config directory with one value per account, by the
//! account's id.

use std::path::PathBuf;

use egui::Id;
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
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

/// One account's value in the memory of the interface; loaded again whenever
/// another account asks.
#[derive(Clone, Default)]
struct Kept<T> {
    account: Option<Uuid>,
    value: T,
}

impl AccountFile {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            written: Mutex::new(None),
        }
    }

    /// `account`'s value; `Null` without one.
    pub fn load(&self, account: Uuid) -> Value {
        let key = account.to_string();
        let Some(path) = paths::file(self.name) else {
            return Value::Null;
        };
        let value = match &*self.written.lock() {
            Some((at, all)) if *at == path => all.get(&key).cloned(),
            _ => paths::read_or_set_aside::<Accounts>(&path).remove(&key),
        };
        value.unwrap_or_default()
    }

    /// Runs `f` on `account`'s value, its default without a readable one.
    pub fn with<T, R>(&self, ctx: &egui::Context, account: Uuid, f: impl FnOnce(&mut T) -> R) -> R
    where
        T: Clone + Default + DeserializeOwned + Send + Sync + 'static,
    {
        ctx.data_mut(|d| {
            let kept =
                d.get_temp_mut_or_default::<Kept<T>>(Id::unique(("account-file", self.name)));
            if kept.account != Some(account) {
                *kept = Kept {
                    account: Some(account),
                    value: serde_json::from_value(self.load(account)).unwrap_or_default(),
                };
            }
            f(&mut kept.value)
        })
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
            slot => {
                let all = paths::read_or_set_aside(&path);
                &mut slot.insert((path.clone(), all)).1
            }
        };
        match value {
            Some(value) => all.insert(account.to_string(), value),
            None => all.remove(&account.to_string()),
        };
        let text = serde_json::to_vec_pretty(all).unwrap_or_default();
        paths::write_latest(path, text, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let config = paths::testing::TempConfig::new("account-file-damaged");
        static FILE: AccountFile = AccountFile::new("list.json");
        std::fs::write(config.dir.join("list.json"), "{halb").unwrap();
        FILE.save(Uuid::from_u128(1), Some(Value::Bool(true)));
        while !paths::flush(std::time::Duration::from_secs(1)) {}
        let aside = config.dir.join("list.json.unreadable");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{halb");
    }
}
