//! The folders closed on the rail (GEL-192): per account, on this device
//! only (web/src/servers/closedFolders.ts).

use serde_json::json;
use uuid::Uuid;

use crate::platform::account_file::AccountFile;

/// Per account, like `collapsed-categories.json`.
static FILE: AccountFile = AccountFile::new("closed-rail-folders.json");

/// `account`'s closed folders.
pub(in crate::screens::shell) fn of(ctx: &egui::Context, account: Uuid) -> Vec<Uuid> {
    FILE.with(ctx, account, |closed: &mut Vec<Uuid>| closed.clone())
}

/// Closes `folder`, or opens it. `existing` are the account's folders:
/// those that are gone are forgotten here.
pub(super) fn toggle(
    ctx: &egui::Context,
    account: Uuid,
    folder: Uuid,
    existing: impl Iterator<Item = Uuid>,
) {
    let value = FILE.with(ctx, account, |closed: &mut Vec<Uuid>| {
        *closed = existing
            .filter(|id| closed.contains(id) != (*id == folder))
            .collect();
        json!(closed)
    });
    FILE.save(account, Some(value));
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;

    #[test]
    fn closed_folders_are_kept_per_account_until_they_are_gone() {
        let _config = TempConfig::new("closed-rail-folders");
        let [ada, bob, a, b] = std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1));
        let ctx = egui::Context::default();
        toggle(&ctx, ada, a, [a, b].into_iter());
        toggle(&ctx, ada, b, [a, b].into_iter());
        assert_eq!(of(&ctx, ada), [a, b]);
        assert!(of(&ctx, bob).is_empty());
        let restarted = egui::Context::default();
        assert_eq!(of(&restarted, ada), [a, b]);
        toggle(&restarted, ada, b, [b].into_iter());
        assert!(of(&restarted, ada).is_empty());
    }

    #[test]
    fn closing_right_after_the_start_keeps_the_folders_of_before() {
        let _config = TempConfig::new("closed-rail-folders-start");
        let [ada, a, b] = std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1));
        toggle(&egui::Context::default(), ada, a, [a, b].into_iter());
        let restarted = egui::Context::default();
        toggle(&restarted, ada, b, [a, b].into_iter());
        assert_eq!(of(&restarted, ada), [a, b]);
    }
}
