//! The skin tone this account chose in the emoji picker, on this device
//! (web/src/messages/emojiTone.ts).

use egui::Id;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::account_file::AccountFile;

/// Per account, like `emoji-usage.json`.
static FILE: AccountFile = AccountFile::new("emoji-tone.json");

/// The skin tones, light to dark, after the yellow default.
pub const TONES: usize = 5;

/// One account's tone; loaded again whenever another account asks.
#[derive(Clone, Default)]
struct Store {
    account: Option<Uuid>,
    tone: usize,
}

fn store_id() -> Id {
    Id::unique("gelabber-emoji-tone")
}

fn load(account: Uuid) -> usize {
    FILE.load(account)
        .as_u64()
        .and_then(|tone| usize::try_from(tone).ok())
        .filter(|tone| *tone <= TONES)
        .unwrap_or(0)
}

/// 0: the yellow default; 1 to [`TONES`]: light to dark.
pub fn get(ctx: &egui::Context, account: Uuid) -> usize {
    ctx.data_mut(|d| {
        let store = d.get_temp_mut_or_default::<Store>(store_id());
        if store.account != Some(account) {
            *store = Store {
                account: Some(account),
                tone: load(account),
            };
        }
        store.tone
    })
}

/// `chooseEmojiTone`. Kept for nobody (the nil id of a signed-out app) only
/// while the app runs.
pub fn choose(ctx: &egui::Context, account: Uuid, tone: usize) {
    ctx.data_mut(|d| {
        d.insert_temp(
            store_id(),
            Store {
                account: Some(account),
                tone,
            },
        );
    });
    if !account.is_nil() {
        let value: Value = json!(tone);
        FILE.save(account, Some(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn each_account_keeps_its_tone() {
        let config = TempConfig::new("emoji-tone");
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let ctx = egui::Context::default();
        assert_eq!(get(&ctx, a), 0);
        choose(&ctx, a, 3);
        assert_eq!(get(&ctx, b), 0);
        choose(&ctx, b, 5);
        assert_eq!(get(&ctx, a), 3);
        let restarted = egui::Context::default();
        assert_eq!(get(&restarted, a), 3);
        assert_eq!(get(&restarted, b), 5);
        while !crate::platform::paths::flush(std::time::Duration::from_secs(1)) {}
        let path = config.dir.join("emoji-tone.json");
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, json!({ a.to_string(): 3, b.to_string(): 5 }));
        drop(config);

        // Something else in the file is the default.
        let config = TempConfig::new("emoji-tone-unknown");
        saved[c.to_string()] = json!(6);
        std::fs::write(config.dir.join("emoji-tone.json"), saved.to_string()).unwrap();
        assert_eq!(get(&restarted, c), 0);
    }
}
