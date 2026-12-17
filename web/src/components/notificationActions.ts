// What can be done with the notifications of a server or conversation,
// shared by its row menu (RowMenu.tsx) and the notification dialog: mark it
// read, mute it for a while, pick its level. Each call saves at once.
import { serverNow } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { formatUntil } from "../i18n/format.ts";
import {
  settingOf,
  useChangeNotificationSetting,
  useMuteClock,
  useNotificationSettings,
  type NotificationSetting,
  type SettingChange,
} from "../messages/notificationSettings.ts";
import { isMuted, type NotifyLevel } from "../messages/notifyLevel.ts";
import { useMarkManyRead, useReadState } from "../messages/readState.ts";
import {
  minutesUntil,
  openNotificationSettings,
  type NotificationTarget,
} from "./notificationTarget.ts";

type MuteKey = "quarterHour" | "hour" | "eightHours" | "day" | "forever";

/** A mute choice whose texts are read in the language shown at the time. */
function mute(key: MuteKey, minutes?: number) {
  return {
    get label() {
      return translate(notifications, `mute.${key}`);
    },
    get short() {
      return translate(notifications, `mute.${key}.short`);
    },
    ...(minutes ? { minutes } : {}),
  };
}

/** How long a mute holds; the last one until it is turned off. `short`
 * fits the dialog's single row of chips. */
export const MUTES: { label: string; short: string; minutes?: number }[] = [
  mute("quarterHour", 15),
  mute("hour", 60),
  mute("eightHours", 8 * 60),
  mute("day", 24 * 60),
  mute("forever"),
];

/** A level choice whose texts are read in the language shown at the time. */
function level(id: NotifyLevel) {
  return {
    level: id,
    get label() {
      return translate(notifications, `level.${id}`);
    },
    get hint() {
      return translate(notifications, `level.${id}.hint`);
    },
  };
}

export const LEVELS: { level: NotifyLevel; label: string; hint: string }[] = [
  level("all"),
  level("mentions"),
  level("none"),
];

export const levelName = (level: NotifyLevel) =>
  LEVELS.find((row) => row.level === level)!.label;

/** The level in force: a channel that follows its server says so
 * ("Wie der Server (…)"), anything else names its level. */
export function levelHint(
  inherits: boolean,
  level: NotifyLevel | null,
  inherited: NotifyLevel,
): string {
  return inherits && level === null
    ? translate(notifications, "level.inherit", {
        level: levelName(inherited),
      })
    : levelName(level ?? "all");
}

/** The running mute in words. */
export function mutedLine(mutedUntil: string | null): string {
  return mutedUntil
    ? translate(notifications, "muted.until", {
        until: formatUntil(mutedUntil),
      })
    : translate(notifications, "muted.untilUnmuted");
}

/** What a row's crossed bell says, or null for no bell: a running mute,
 * else the row's own level "Nichts". */
export function rowBell(
  mute: { muted_until: string | null } | null,
  ownLevel: NotifyLevel | null,
): string | null {
  if (mute) return mutedLine(mute.muted_until);
  return ownLevel === "none" ? translate(notifications, "row.levelNone") : null;
}

/** A target's own setting before a change: what "Rückgängig" puts back. */
export type Snapshot = Pick<
  NotificationSetting,
  "level" | "muted" | "muted_until"
>;

/** The change that puts `snapshot` back at `now`: a mute keeps the end it
 * had, and one whose end has passed is not put back. The voice push stays
 * as it is. */
export function restoring(snapshot: Snapshot, now: number): SettingChange {
  const muted = isMuted(snapshot, now);
  return {
    level: snapshot.level,
    muted,
    ...(muted && snapshot.muted_until
      ? { mute_minutes: minutesUntil(snapshot.muted_until, now) }
      : {}),
  };
}

export function useNotificationActions(target: NotificationTarget) {
  const { data: settings } = useNotificationSettings();
  const change = useChangeNotificationSetting();
  const markMany = useMarkManyRead();
  const { data: reads } = useReadState();
  const now = useMuteClock();
  const own = settingOf(settings, target.scope, target.id);
  const server = target.serverId
    ? settingOf(settings, "server", target.serverId)
    : null;
  return {
    own,
    muted: isMuted(own, now),
    /** Something to mark read, muted or not. */
    unread: (reads ?? []).some(
      (row) =>
        row.unread_count > 0 &&
        (target.allDms
          ? row.server_id === null
          : target.scope === "server"
            ? row.server_id === target.id
            : row.channel_id === target.id),
    ),
    serverMuted: server ? isMuted(server, now) : false,
    /** What "Wie der Server" means for a channel. */
    inherited: (server?.level ?? "all") as NotifyLevel,
    /** Whether a level choice is the one set; `null` is "Wie der Server". */
    isLevel: (level: NotifyLevel | null) =>
      target.serverId ? own.level === level : (own.level ?? "all") === level,
    mute: (minutes?: number) =>
      change(target.scope, target.id, {
        level: own.level,
        muted: true,
        ...(minutes ? { mute_minutes: minutes } : {}),
      }),
    unmute: () =>
      change(target.scope, target.id, { level: own.level, muted: false }),
    /** A new level keeps a running mute and its end. */
    setLevel: (level: NotifyLevel | null) =>
      change(target.scope, target.id, {
        // A server at "all" needs no row of its own.
        level: !target.serverId && level === "all" ? null : level,
        muted: own.muted,
        ...(own.muted && own.muted_until
          ? { mute_minutes: minutesUntil(own.muted_until, now) }
          : {}),
      }),
    /** The server's voice push (#616); level and mute stay as they are. */
    voice: own.voice,
    setVoice: (voice: boolean) =>
      change(target.scope, target.id, {
        level: own.level,
        muted: own.muted,
        ...(own.muted && own.muted_until
          ? { mute_minutes: minutesUntil(own.muted_until, now) }
          : {}),
        voice,
      }),
    restore: (snapshot: Snapshot) =>
      change(target.scope, target.id, restoring(snapshot, serverNow())),
    markRead: () =>
      markMany(
        target.allDms
          ? { all: "dms" }
          : target.scope === "server"
            ? { server: target.id }
            : { channel: target.id },
      ),
    openSettings: () => openNotificationSettings(target),
  };
}
