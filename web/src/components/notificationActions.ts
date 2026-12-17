// What can be done with the notifications of a server or conversation,
// shared by its row menu (RowMenu.tsx) and the notification dialog: mark it
// read, mute it for a while, pick its level, a server's Live notices. Each
// call saves at once.
import { serverNow } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { formatUntil } from "../i18n/format.ts";
import { useNotificationPrivacy } from "../messages/notificationPrivacy.ts";
import { minutesOf, type ModeDuration } from "../presence/mode.ts";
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
import { useServers } from "../servers/queries.ts";
import { liveWanted } from "../voice/liveNotices.ts";
import {
  minutesUntil,
  openNotificationSettings,
  type NotificationTarget,
} from "./notificationTarget.ts";

type MuteKey =
  | "quarterHour"
  | "hour"
  | "threeHours"
  | "eightHours"
  | "day"
  | "threeDays"
  | "forever";

/** A mute choice whose texts are read in the language shown at the time. */
function mute(key: MuteKey, duration: ModeDuration) {
  const minutes = minutesOf(duration);
  return {
    duration,
    get label() {
      return translate(notifications, `mute.${key}`);
    },
    get short() {
      return translate(notifications, `mute.${key}.short`);
    },
    ...(minutes ? { minutes } : {}),
  };
}

/** How long a mute or a presence mode holds (GEL-199): the last one until
 * it is turned off. `short` fits the dialog's single row of chips;
 * `duration` is the presence API's name for it. */
export const MUTES: {
  duration: ModeDuration;
  label: string;
  short: string;
  minutes?: number;
}[] = [
  mute("quarterHour", "15m"),
  mute("hour", "1h"),
  mute("threeHours", "3h"),
  mute("eightHours", "8h"),
  mute("day", "24h"),
  mute("threeDays", "3d"),
  mute("forever", "forever"),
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

/** The level choice `null` stands for, named with what it means: a
 * channel's "Wie der Server (…)", a server's default (GEL-203). Direct
 * messages inherit nothing. */
export function inheritLabel(
  target: NotificationTarget,
  inherited: NotifyLevel,
): string | null {
  const key = target.serverId
    ? "level.inherit"
    : target.scope === "server" && !target.allDms
      ? "level.serverDefault"
      : null;
  return key
    ? translate(notifications, key, { level: levelName(inherited) })
    : null;
}

/** The level in force: a level that follows ("Wie der Server (…)", a
 * server's default) says so, anything else names its level. */
export function levelHint(
  target: NotificationTarget,
  level: NotifyLevel | null,
  inherited: NotifyLevel,
): string {
  return (
    (level === null ? inheritLabel(target, inherited) : null) ??
    levelName(level ?? "all")
  );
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
  // A change of something else keeps a running mute and its end.
  const runningMute =
    own.muted && own.muted_until
      ? { mute_minutes: minutesUntil(own.muted_until, now) }
      : {};
  const server = target.serverId
    ? settingOf(settings, "server", target.serverId)
    : null;
  // The server's own default (GEL-203), from the list the rail keeps.
  const serverId =
    target.serverId ?? (target.scope === "server" ? target.id : undefined);
  const { data: servers } = useServers();
  const serverDefault: NotifyLevel =
    servers?.find((row) => row.id === serverId)?.default_notify_level ?? "all";
  const { data: privacy } = useNotificationPrivacy();
  /** Level and mute as they are, with one more change of a server's. */
  const keeping = (
    extra: Pick<SettingChange, "voice" | "live" | "suppress_everyone">,
  ) =>
    change(target.scope, target.id, {
      level: own.level,
      muted: own.muted,
      ...runningMute,
      ...extra,
    });
  const serverMuted = server ? isMuted(server, now) : false;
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
    serverMuted,
    /** The channel's server while its mute silences the channel (GEL-199). */
    mutedServer:
      server && serverMuted
        ? {
            name:
              servers?.find((row) => row.id === target.serverId)?.name ?? "",
            own: {
              level: server.level,
              muted: server.muted,
              muted_until: server.muted_until,
            },
          }
        : null,
    unmuteServer: () =>
      target.serverId && server
        ? change("server", target.serverId, {
            level: server.level,
            muted: false,
          })
        : Promise.resolve(),
    restoreServer: (snapshot: Snapshot) =>
      target.serverId
        ? change("server", target.serverId, restoring(snapshot, serverNow()))
        : Promise.resolve(),
    /** What `null` means: for a channel "Wie der Server", the server's own
     * level or its default; for a server its default. */
    inherited: server?.level ?? serverDefault,
    /** Whether a level choice is the one set; `null` inherits. A direct
     * message has nothing to inherit, so `null` is "all" there. */
    isLevel: (level: NotifyLevel | null) =>
      target.scope === "server" || target.serverId
        ? own.level === level
        : (own.level ?? "all") === level,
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
        level,
        muted: own.muted,
        ...runningMute,
      }),
    /** The server's voice push (#616); level and mute stay as they are. */
    voice: own.voice,
    setVoice: (voice: boolean) => keeping({ voice }),
    /** A server's Live notices in force (GEL-235): its own choice, else as
     * the account's switch and the server's level make it. */
    live: liveWanted(
      own.live,
      privacy?.live_notices ?? true,
      own.level ?? serverDefault,
    ),
    /** Saved as the server's own choice; level and mute stay as they are. */
    setLive: (live: boolean) => keeping({ live }),
    /** The server ignores `@everyone` and `@here` for this member
     * (GEL-207); level, mute and the rest stay as they are. */
    suppressEveryone: own.suppress_everyone,
    setSuppressEveryone: (suppress: boolean) =>
      keeping({ suppress_everyone: suppress }),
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
