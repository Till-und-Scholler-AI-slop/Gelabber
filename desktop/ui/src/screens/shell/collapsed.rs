//! The categories folded in the channel list (GEL-171): per account and
//! server, on this device only (web/src/servers/collapsedCategories.ts).

use std::collections::HashMap;

use egui::Id;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::account_file::AccountFile;

/// Per account, like `emoji-tone.json`.
static FILE: AccountFile = AccountFile::new("collapsed-categories.json");

/// Each server's folded categories.
type Folded = HashMap<Uuid, Vec<Uuid>>;

/// One account's; loaded again whenever another account asks.
#[derive(Clone, Default)]
struct Store {
    account: Option<Uuid>,
    folded: Folded,
}

fn with_folded<R>(ctx: &egui::Context, account: Uuid, f: impl FnOnce(&mut Folded) -> R) -> R {
    ctx.data_mut(|d| {
        let store = d.get_temp_mut_or_default::<Store>(Id::unique("gelabber-collapsed-categories"));
        if store.account != Some(account) {
            *store = Store {
                account: Some(account),
                folded: serde_json::from_value(FILE.load(account)).unwrap_or_default(),
            };
        }
        f(&mut store.folded)
    })
}

/// `account`'s folded categories of `server`.
pub fn of(ctx: &egui::Context, account: Uuid, server: Uuid) -> Vec<Uuid> {
    with_folded(ctx, account, |folded| {
        folded.get(&server).cloned().unwrap_or_default()
    })
}

/// Folds `category`, or unfolds it. `existing` are the server's categories:
/// those deleted since are forgotten here.
pub fn toggle(
    ctx: &egui::Context,
    account: Uuid,
    server: Uuid,
    category: Uuid,
    existing: impl Iterator<Item = Uuid>,
) {
    let value: Value = with_folded(ctx, account, |folded| {
        let before = folded.remove(&server).unwrap_or_default();
        let after: Vec<Uuid> = existing
            .filter(|id| before.contains(id) != (*id == category))
            .collect();
        if !after.is_empty() {
            folded.insert(server, after);
        }
        json!(folded)
    });
    FILE.save(account, Some(value));
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    /// Kept over a restart, per account and server; a deleted category is
    /// forgotten.
    #[test]
    fn folded_categories_are_kept_per_account_and_server() {
        let _config = TempConfig::new("collapsed-categories");
        let [ada, bob, home, other, a, b] = std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1));
        let ctx = egui::Context::default();
        toggle(&ctx, ada, home, a, [a, b].into_iter());
        toggle(&ctx, ada, home, b, [a, b].into_iter());
        assert_eq!(of(&ctx, ada, home), [a, b]);
        assert!(of(&ctx, ada, other).is_empty());
        assert!(of(&ctx, bob, home).is_empty());
        let restarted = egui::Context::default();
        assert_eq!(of(&restarted, ada, home), [a, b]);
        toggle(&restarted, ada, home, b, [b].into_iter());
        assert!(of(&restarted, ada, home).is_empty());
    }
}
