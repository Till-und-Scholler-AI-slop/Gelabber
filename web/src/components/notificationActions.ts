// What can be done with the notifications of a server, category or conversation,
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
import { useRawServer, useServers } from "../servers/queries.ts";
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
    ...(minutes ? { minutes } : {}),
  };
}

/** How long a mute or a presence mode holds (GEL-199): the last one until
 * it is turned off. `duration` is the presence API's name for it. */
export const MUTES: {
  duration: ModeDuration;
  label: string;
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
  };
}

export const LEVELS: { level: NotifyLevel; label: string }[] = [
  level("all"),
  level("mentions"),
  level("none"),
];

export const levelName = (level: NotifyLevel) =>
  LEVELS.find((row) => row.level === level)!.label;

/** The level a target without its own gets, and what gives it: a channel's
 * category where that has a level (GEL-171), else the server. */
export type Inherited = { level: NotifyLevel; from: "category" | "server" };

/** The level choice `null` stands for, named with what it means: a
 * channel's "Wie die Kategorie (…)" or "Wie der Server (…)", a server's
 * default (GEL-203). Direct messages inherit nothing. */
export function inheritLabel(
  target: NotificationTarget,
  inherited: Inherited,
): string | null {
  const key = target.serverId
    ? inherited.from === "category"
      ? "level.inheritCategory"
      : "level.inherit"
    : target.scope === "server" && !target.allDms
      ? "level.serverDefault"
      : null;
  return key
    ? translate(notifications, key, { level: levelName(inherited.level) })
    : null;
}

/** A target's levels to choose from. The one it gets without a choice says so,
 * and choosing it goes on following what gives it (`null`); a conversation
 * has nothing to follow. */
export function levelChoices(
  target: NotificationTarget,
  own: NotifyLevel | null,
  inherited: Inherited,
): { level: NotifyLevel | null; label: string; checked: boolean }[] {
  const follows = target.scope === "server" || Boolean(target.serverId);
  const shown = own ?? (follows ? inherited.level : "all");
  return LEVELS.map(({ level, label }) => {
    const standard = follows && inherited.level === level;
    return {
      level: standard ? null : level,
      label: standard
        ? translate(notifications, "level.standard", { level: label })
        : label,
      checked: shown === level,
    };
  });
}

/** The level in force: a level that follows ("Wie der Server (…)", a
 * server's default) says so, anything else names its level. */
export function levelHint(
  target: NotificationTarget,
  level: NotifyLevel | null,
  inherited: Inherited,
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

/** What lies above a target and whose mute silences it too: its server
 * (GEL-199), or a channel's category (GEL-171). */
export type MutedAbove = {
  scope: "category" | "server";
  id: string;
  name: string;
  own: Snapshot;
};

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

const snapshotOf = ({ level, muted, muted_until }: Snapshot): Snapshot => ({
  level,
  muted,
  muted_until,
});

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
  const { data: detail } = useRawServer(target.serverId);
  const categoryId =
    target.scope === "channel"
      ? detail?.channels.find((row) => row.id === target.id)?.category_id
      : null;
  const category = categoryId
    ? settingOf(settings, "category", categoryId)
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
  // The server first: while it is muted, lifting the category's mute would
  // change nothing you notice.
  const mutedAbove: MutedAbove | null =
    server && isMuted(server, now)
      ? {
          scope: "server",
          id: server.id,
          name: servers?.find((row) => row.id === server.id)?.name ?? "",
          own: snapshotOf(server),
        }
      : category && own.level === null && isMuted(category, now)
        ? {
            scope: "category",
            id: category.id,
            name:
              detail?.categories.find((row) => row.id === category.id)?.name ??
              "",
            own: snapshotOf(category),
          }
        : null;
  const inside = new Set(
    target.scope === "category"
      ? detail?.channels
          .filter((row) => row.category_id === target.id)
          .map((row) => row.id)
      : [],
  );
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
            : target.scope === "category"
              ? inside.has(row.forum_id ?? row.channel_id)
              : (target.forum ? row.forum_id : row.channel_id) === target.id),
    ),
    mutedAbove,
    unmuteAbove: () =>
      mutedAbove
        ? change(mutedAbove.scope, mutedAbove.id, {
            level: mutedAbove.own.level,
            muted: false,
          })
        : Promise.resolve(),
    restoreAbove: ({ scope, id, own }: MutedAbove) =>
      change(scope, id, restoring(own, serverNow())),
    /** What `null` means: for a channel its category's level, where it has
     * one, or "Wie der Server", the server's own level or its default; for a
     * category likewise the server's; for a server its default. */
    inherited: (category?.level
      ? { level: category.level, from: "category" }
      : {
          level: server?.level ?? serverDefault,
          from: "server",
        }) as Inherited,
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
            : target.scope === "category"
              ? { category: target.id }
              : target.forum
                ? { forum: target.id }
                : { channel: target.id },
      ),
    openSettings: () => openNotificationSettings(target),
  };
}
