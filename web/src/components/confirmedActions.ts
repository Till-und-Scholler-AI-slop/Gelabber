// A notification change made from a menu says what it did, with
// "Rückgängig" that saves the setting as it was (GEL-195) or puts the read
// positions back (GEL-225). The dialog shows its state in place instead.
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useMarkManyRead, useReadState } from "../messages/readState.ts";
import { MUTES, levelHint } from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import type { NotificationMenuActions } from "./rowMenuEntries.ts";
import { notify, notifyError } from "./toasts.ts";

/** Says `message` with "Rückgängig", which runs `undo`; a failed undo says
 * so. */
export function confirmWithUndo(
  message: string,
  undo: () => Promise<unknown>,
): void {
  notify(message, {
    action: {
      label: translate(notifications, "undo"),
      onClick: () =>
        void undo().catch((error) =>
          notifyError(error, translate(shell, "rowMenu.notSaved")),
        ),
    },
  });
}

/** "Alles als gelesen markieren" (GEL-225), from the direct messages'
 * menu and the quick switcher. `unread`: something to mark read. */
export function useMarkEverythingRead() {
  const markMany = useMarkManyRead();
  const { data: reads } = useReadState();
  return {
    unread: (reads ?? []).some((row) => row.unread_count > 0),
    markRead: async () =>
      confirmWithUndo(
        translate(notifications, "done.everythingRead"),
        await markMany({ all: "all" }),
      ),
  };
}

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
    confirmWithUndo(message, () => actions.restore(before));
  return {
    ...actions,
    mute: async (minutes) => {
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
    // "Rückgängig" mutes the server or category again as it was.
    unmuteAbove: async () => {
      const above = actions.mutedAbove;
      await actions.unmuteAbove();
      if (!above) return;
      notify(translate(notifications, "done.unmuted", { name: above.name }), {
        action: {
          label: translate(notifications, "undo"),
          onClick: () =>
            void actions
              .restoreAbove(above)
              .catch((error) =>
                notifyError(error, translate(shell, "rowMenu.notSaved")),
              ),
        },
      });
    },
    setLevel: async (level) => {
      await actions.setLevel(level);
      done(
        translate(notifications, "done.level", {
          name,
          level: levelHint(target, level, actions.inherited),
        }),
      );
    },
    markRead: async () => {
      const undo = await actions.markRead();
      confirmWithUndo(
        target.allDms
          ? translate(notifications, "done.allDmsRead")
          : translate(notifications, "done.markedRead", { name }),
        undo,
      );
      return undo;
    },
  };
}
