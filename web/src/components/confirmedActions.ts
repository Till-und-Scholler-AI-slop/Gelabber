// A notification change made from a menu says what it did, with
// "Rückgängig" that saves the setting as it was (GEL-195). Marking read
// cannot be undone yet. The dialog shows its state in place instead.
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import type { NotifyLevel } from "../messages/notifyLevel.ts";
import { MUTES, levelHint } from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import type { NotificationMenuActions } from "./rowMenuEntries.ts";
import { notify, notifyError } from "./toasts.ts";

/** `actions` whose changes confirm themselves once saved; a failed save
 * rejects as before and confirms nothing. */
export function confirmedActions(
  target: NotificationTarget,
  actions: NotificationMenuActions,
): NotificationMenuActions {
  const { name } = target;
  const { level, muted, muted_until } = actions.own;
  const before = { level, muted, muted_until };
  const done = (message: string) =>
    notify(message, {
      action: {
        label: translate(notifications, "undo"),
        onClick: () =>
          void actions
            .restore(before)
            .catch((error: unknown) =>
              notifyError(error, translate(shell, "rowMenu.notSaved")),
            ),
      },
    });
  return {
    ...actions,
    mute: async (minutes?: number) => {
      await actions.mute(minutes);
      const duration = minutes
        ? MUTES.find((mute) => mute.minutes === minutes)?.label
        : undefined;
      done(
        duration
          ? translate(notifications, "done.muted", { name, duration })
          : translate(notifications, "done.mutedForever", { name }),
      );
    },
    unmute: async () => {
      await actions.unmute();
      done(translate(notifications, "done.unmuted", { name }));
    },
    setLevel: async (level: NotifyLevel | null) => {
      await actions.setLevel(level);
      done(
        translate(notifications, "done.level", {
          name,
          level: levelHint(Boolean(target.serverId), level, actions.inherited),
        }),
      );
    },
    markRead: async () => {
      await actions.markRead();
      notify(
        target.allDms
          ? translate(notifications, "done.allDmsRead")
          : translate(notifications, "done.markedRead", { name }),
      );
    },
  };
}
