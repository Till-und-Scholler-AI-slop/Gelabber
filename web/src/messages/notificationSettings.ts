// Notification settings per server, category (GEL-171) and channel or DM
// (issue #242): a level and a mute, and a server's choice of Live notices
// (GEL-235). The unread rows carry the effective result, so badges and
// notifications read those; this module only lists and changes the own
// settings, for the menu that shows them.
import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { create } from "zustand";

import { api, ApiError, serverNow } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { getGateway } from "../ws/client.ts";
import { refreshNotificationPrivacy } from "./notificationPrivacy.ts";
import { isMuted, type NotifyLevel } from "./notifyLevel.ts";
import { refreshReadState, useReadState } from "./readState.ts";

export type NotificationScope = "server" | "category" | "channel";

export type NotificationSetting = {
  scope: NotificationScope;
  id: string;
  /** null: as the category or server above it, or the server's default (a
   * server, GEL-203). */
  level: NotifyLevel | null;
  muted: boolean;
  muted_until: string | null;
  /** A server's only (#616): push when someone starts a call there. */
  voice: boolean;
  /** A server's only (GEL-235): Live notices on or off, whatever the
   * level; null while no choice is made (liveNotices.ts `liveWanted`). */
  live: boolean | null;
  /** A server's only (GEL-207): `@everyone` and `@here` neither notify
   * nor count as a mention there. */
  suppress_everyone: boolean;
};

export type SettingChange = {
  level: NotifyLevel | null;
  muted: boolean;
  /** With `muted`: for this long; absent until turned back on. */
  mute_minutes?: number;
  /** A server's only; absent leaves it as it is. */
  voice?: boolean;
  /** A server's only; absent leaves it as it is. */
  live?: boolean;
  suppress_everyone?: boolean;
};

export const settingsKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "notification-settings"] as const;

/** Whether the server has notification settings and "mark as read" for
 * categories. A v0.30 server has none (remove in v0.32). */
export const useCategoriesSupported = create<{ supported: boolean }>(() => ({
  supported: false,
}));

/** Categories come apart from servers and channels: a v0.30 desktop app
 * reads no other scope. */
async function listCategorySettings(
  signal?: AbortSignal,
): Promise<NotificationSetting[]> {
  try {
    const rows = await api<NotificationSetting[]>(
      "/category-notification-settings",
      { signal },
    );
    useCategoriesSupported.setState({ supported: true });
    return rows;
  } catch (error) {
    // A v0.30 server (remove in v0.32).
    if (!(error instanceof ApiError) || error.status !== 404) throw error;
    useCategoriesSupported.setState({ supported: false });
    return [];
  }
}

export const listNotificationSettings = async (signal?: AbortSignal) =>
  (
    await Promise.all([
      api<NotificationSetting[]>("/notification-settings", { signal }),
      listCategorySettings(signal),
    ])
  ).flat();

const SCOPE_PATH = {
  server: "servers",
  category: "categories",
  channel: "channels",
} satisfies Record<NotificationScope, string>;

export const putNotificationSetting = (
  scope: NotificationScope,
  id: string,
  change: SettingChange,
) =>
  api<NotificationSetting>(
    `/${SCOPE_PATH[scope]}/${id}/notification-settings`,
    {
      method: "PUT",
      body: change,
    },
  );

export function useNotificationSettings() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: settingsKey({ userId, generation }),
    queryFn: ({ signal }) => listNotificationSettings(signal),
    enabled: Boolean(userId),
    staleTime: 60_000,
  });
}

/** The own setting of one server, category or conversation; inheriting when absent. */
export function settingOf(
  settings: readonly NotificationSetting[] | undefined,
  scope: NotificationScope,
  id: string,
): NotificationSetting {
  return (
    settings?.find((row) => row.scope === scope && row.id === id) ?? {
      scope,
      id,
      level: null,
      muted: false,
      muted_until: null,
      voice: false,
      live: null,
      suppress_everyone: false,
    }
  );
}

/** Where a server channel is, as far as its notifications follow it. */
export type InServer = {
  id: string;
  defaultLevel: NotifyLevel;
  categoryId: string | null;
};

/** The effective level and mute of a conversation without an unread row
 * yet, in the shape of an unread row's, as the server works them out: the
 * conversation's own level, else its category's (GEL-171), else its
 * server's, else the server's default (GEL-203), "all" for a DM; muted while
 * its own mute, its server's or, without a level of its own, its category's
 * holds at `now`; `@everyone` and `@here` ignored as its server says
 * (GEL-207). A DM has no server. Unknown settings: undefined. */
export function conversationSetting(
  settings: readonly NotificationSetting[] | undefined,
  channelId: string,
  inServer: InServer | null,
  now: number,
):
  | {
      level: NotifyLevel;
      muted: boolean;
      muted_until: string | null;
      suppress_everyone: boolean;
    }
  | undefined {
  if (!settings) return undefined;
  const own = settingOf(settings, "channel", channelId);
  const server = inServer ? settingOf(settings, "server", inServer.id) : null;
  const category = inServer?.categoryId
    ? settingOf(settings, "category", inServer.categoryId)
    : null;
  const holding = [own, own.level === null ? category : null, server].filter(
    (setting): setting is NotificationSetting =>
      !!setting && isMuted(setting, now),
  );
  const ends = holding.map((setting) => setting.muted_until);
  return {
    level:
      own.level ??
      category?.level ??
      server?.level ??
      inServer?.defaultLevel ??
      "all",
    muted: holding.length > 0,
    muted_until:
      holding.length === 0 || ends.includes(null)
        ? null
        : ends.reduce((a, b) => (Date.parse(a!) >= Date.parse(b!) ? a : b)),
    suppress_everyone: server?.suppress_everyone ?? false,
  };
}

async function refreshAll(client: QueryClient, stamp: ScopeStamp) {
  if (!stampHolds(stamp)) return;
  await Promise.all([
    client.invalidateQueries({ queryKey: settingsKey(stamp), exact: true }),
    refreshNotificationPrivacy(client, stamp),
    refreshReadState(client, stamp),
  ]);
}

/** Changes a setting, then the badges that follow from it. */
export function useChangeNotificationSetting() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return async (
    scope: NotificationScope,
    id: string,
    change: SettingChange,
  ) => {
    const stamp = { userId, generation };
    const saved = await putNotificationSetting(scope, id, change);
    if (!stampHolds(stamp)) return saved;
    client.setQueryData<NotificationSetting[]>(settingsKey(stamp), (rows) => [
      ...(rows ?? []).filter((row) => row.scope !== scope || row.id !== id),
      ...(saved.level ||
      saved.muted ||
      saved.voice ||
      saved.live !== null ||
      saved.suppress_everyone
        ? [saved]
        : []),
    ]);
    await refreshReadState(client, stamp);
    return saved;
  };
}

/** Another device (or tab) changed a setting: the gateway says so. */
export function useNotificationSettingsBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) => {
      if (frame.op === "ns") void refreshAll(client, stamp);
    });
  }, [client, userId, generation]);
}

/** The server clock for mutes, ticking only while a mute with an end is
 * running: a badge comes back when its mute runs out. */
export function useMuteClock(): number {
  const { data } = useReadState();
  return useClockFor(data);
}

function useClockFor(
  mutes:
    | readonly { muted?: boolean; muted_until?: string | null }[]
    | undefined,
): number {
  const timed = (mutes ?? []).some((row) => row.muted && row.muted_until);
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!timed) return;
    const timer = window.setInterval(() => setTick((n) => n + 1), 30_000);
    return () => window.clearInterval(timer);
  }, [timed]);
  return serverNow();
}

/** The conversation's mute (its own, its category's or its server's) that
 * holds right now, with its end; null when none does. */
export function useChannelMute(
  channelId: string,
): { muted_until: string | null } | null {
  const now = useMuteClock();
  const { data } = useReadState();
  const row = data?.find((row) => row.channel_id === channelId);
  return row && isMuted(row, now)
    ? { muted_until: row.muted_until ?? null }
    : null;
}

/** The ids of the `channels` muted right now by themselves or through their
 * category, whatever their server's mute (GEL-182). */
export function useMutedChannels(
  channels: readonly { id: string; category_id: string | null }[],
): string[] {
  const { data } = useNotificationSettings();
  const now = useClockFor(data);
  return channels
    .filter(({ id, category_id }) => {
      const own = settingOf(data, "channel", id);
      return (
        isMuted(own, now) ||
        // A level of its own takes a channel out of its category's mute.
        (own.level === null &&
          category_id !== null &&
          isMuted(settingOf(data, "category", category_id), now))
      );
    })
    .map(({ id }) => id);
}

/** The conversation's own level; null while it follows its server. */
export function useOwnLevel(channelId: string): NotifyLevel | null {
  const { data } = useNotificationSettings();
  return settingOf(data, "channel", channelId).level;
}

/** A category's own mute that holds right now, with its end, and its own
 * level. */
export function useCategorySetting(categoryId: string): {
  mute: { muted_until: string | null } | null;
  level: NotifyLevel | null;
} {
  const now = useMuteClock();
  const { data } = useNotificationSettings();
  const own = settingOf(data, "category", categoryId);
  return {
    mute: isMuted(own, now) ? { muted_until: own.muted_until } : null,
    level: own.level,
  };
}

/** The server itself is muted right now. */
export function useServerMuted(serverId: string): boolean {
  const now = useMuteClock();
  const { data } = useNotificationSettings();
  return isMuted(settingOf(data, "server", serverId), now);
}
