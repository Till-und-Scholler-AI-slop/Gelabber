// The channel list with who sits in each voice channel below it: a row per
// person, or one row of avatars for a busy channel (GEL-165).

import { useMemo } from "react";
import { create } from "zustand";

import type { AvatarFrameFields } from "../auth/types.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { compareNames } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { unreadKind } from "../messages/notifyLevel.ts";
import { useMutedChannels } from "../messages/notificationSettings.ts";
import { useBadges } from "../messages/useBadge.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useUserId } from "../auth/scope.ts";
import {
  collapsedIn,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import { useListOptions } from "../servers/listOptions.ts";
import { foldRows, personalRows, type ListedRow } from "../servers/rows.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import {
  EMPTY_LIVE,
  EMPTY_OCCUPANCY,
  useVoiceRoster,
  type LiveMap,
  type ServerCalls,
  type VoiceFlags,
} from "../voice/roster.ts";
import { useVoice } from "../voice/session.ts";

/** Up to this many people a voice channel lists by name unless the user
 * chose otherwise, and this many avatars its compact row shows. */
export const CROWD_AVATARS = 8;

export type ParticipantRow = {
  kind: "participant";
  key: string;
  member: Pick<
    Member,
    "user_id" | "name" | "avatar_url" | "server_avatar_url"
  > &
    AvatarFrameFields;
  flags: VoiceFlags;
  live: boolean;
};

/** A voice channel's people in one row, where there are many or the user
 * wants no names: their avatars, or while `open` the button over the names
 * that folds them again. */
export type CrowdRow = {
  kind: "crowd";
  key: string;
  channelId: string;
  people: ParticipantRow[];
  open: boolean;
  /** The server shows "avatars only" (GEL-182): the row says their names. */
  named: boolean;
};

/** The status of a voice channel's call, under its name (GEL-162). */
export type StatusRow = { kind: "status"; key: string; text: string };

export type SidebarRow = ListedRow | StatusRow | ParticipantRow | CrowdRow;

/** The busy channels the user opened, until the page is closed. */
export const useOpenCrowds = create<Readonly<Record<string, true>>>(() => ({}));

export function toggleCrowd(channelId: string): void {
  useOpenCrowds.setState((open) => {
    const { [channelId]: was, ...rest } = open;
    return was ? rest : { ...open, [channelId]: true };
  }, true);
}

/** Nobody hears them, so they never count as speaking. */
export function silenced(flags: VoiceFlags): boolean {
  return Boolean(
    flags.muted || flags.deafened || flags.modMuted || flags.modDeafened,
  );
}

/** `names`: up to how many people a voice channel lists by name. */
function withParticipants(
  rows: ListedRow[],
  server: ServerDetail,
  occupancy: Record<string, VoiceFlags>,
  live: LiveMap,
  calls: ServerCalls | undefined,
  names: number,
  open: Readonly<Record<string, true>>,
): SidebarRow[] {
  const members = new Map(server.members.map((m) => [m.user_id, m]));
  const byChannel = new Map<string, ParticipantRow[]>();
  for (const [userId, flags] of Object.entries(occupancy)) {
    const member = members.get(userId) ?? {
      user_id: userId,
      name: translate(shell, "someone"),
      avatar_url: null,
      server_avatar_url: null,
    };
    const list = byChannel.get(flags.channelId) ?? [];
    list.push({
      kind: "participant",
      key: `participant:${flags.channelId}:${userId}`,
      member,
      flags,
      live: Boolean(live[flags.channelId]?.[userId]),
    });
    byChannel.set(flags.channelId, list);
  }
  if (byChannel.size === 0) return rows;
  return rows.flatMap((row): SidebarRow[] => {
    if (row.kind !== "channel" || row.channel.kind !== "voice") return [row];
    const channelId = row.channel.id;
    const inside = byChannel.get(channelId);
    if (!inside) return [row];
    inside.sort((a, b) => compareNames(a.member.name, b.member.name));
    const text = calls?.[channelId]?.status;
    const head: SidebarRow[] = text
      ? [row, { kind: "status", key: `status:${channelId}`, text }]
      : [row];
    if (inside.length <= names) return [...head, ...inside];
    const crowd: CrowdRow = {
      kind: "crowd",
      key: `crowd:${channelId}`,
      channelId,
      // Lives first: they are what someone looks for.
      people: [...inside].sort((a, b) => Number(b.live) - Number(a.live)),
      open: open[channelId] === true,
      named: names === 0,
    };
    return crowd.open ? [...head, crowd, ...inside] : [...head, crowd];
  });
}

/** As one string, which stays the same while the ids do. */
const useIds = (ids: readonly string[]) => {
  const joined = ids.join(" ");
  return useMemo(() => joined.split(" ").filter(Boolean), [joined]);
};

/**
 * The channel list as the user has it, before categories are folded: their
 * pinned channels first, and without the muted ones if they hide those. A
 * muted channel stays while it has a mention, is open, holds the own call or
 * has people in it. `unseen` are the channels that do not stand in the place
 * they have for everyone.
 */
export function usePersonalRows(
  server: ServerDetail | undefined,
  activeChannelId?: string,
): { rows: ListedRow[]; unseen: ReadonlySet<string> } {
  const serverId = server?.id ?? "";
  const { hideMuted, pinned } = useListOptions(useUserId(), serverId);
  const callChannelId = useVoice((s) => s.channelId);
  const occupied = useVoiceRoster((s) =>
    Object.values(s.byServer[serverId] ?? EMPTY_OCCUPANCY)
      .map((flags) => flags.channelId)
      .join(" "),
  ).split(" ");
  const badges = useBadges();
  const muted = useMutedChannels(server && hideMuted ? server.channels : []);
  const hidden = useIds(
    muted.filter((id) => {
      const badge = badges.get(id);
      return !(
        id === activeChannelId ||
        id === callChannelId ||
        occupied.includes(id) ||
        (badge && unreadKind(badge) === "mention")
      );
    }),
  );
  // The headings in the rows are in the current language.
  const locale = useCurrentLocale();
  return useMemo(
    () => ({
      rows: server ? personalRows(server, pinned, new Set(hidden)) : [],
      unseen: new Set([...pinned, ...hidden]),
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see locale
    [server, pinned, hidden, locale],
  );
}

/**
 * The channel list's rows, with who sits in each voice channel. A folded
 * category keeps the channels someone still looks for there: those with a
 * badge, the open one, the own call's and voice channels with people.
 */
export function useSidebarRows(
  server: ServerDetail,
  activeChannelId?: string,
): SidebarRow[] {
  const userId = useUserId();
  const collapsed = useCollapsedCategories((s) =>
    collapsedIn(s, userId, server.id),
  );
  const callChannelId = useVoice((s) => s.channelId);
  const badges = useBadges();
  // As one string: the badges are a new map each time.
  const unread = server.channels
    .flatMap(({ id }) => {
      const badge = badges.get(id);
      return badge && unreadKind(badge) ? [id] : [];
    })
    .join(" ");
  const live = useVoiceRoster((s) => s.live[server.id] ?? EMPTY_LIVE);
  const occupancy = useVoiceRoster(
    (s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY,
  );
  const calls = useVoiceRoster((s) => s.calls[server.id]);
  const { rows } = usePersonalRows(server, activeChannelId);
  const always = useInterfacePreferences((s) => s.participantNames);
  const { avatarsOnly } = useListOptions(userId, server.id);
  const names = avatarsOnly ? 0 : always ? Infinity : CROWD_AVATARS;
  const open = useOpenCrowds();
  return useMemo(
    () =>
      withParticipants(
        foldRows(
          rows,
          collapsed,
          new Set([
            ...unread.split(" "),
            ...Object.values(occupancy).map((flags) => flags.channelId),
            ...[activeChannelId, callChannelId].filter((id) => id != null),
          ]),
        ),
        server,
        occupancy,
        live,
        calls,
        names,
        open,
      ),
    [
      server,
      rows,
      collapsed,
      unread,
      activeChannelId,
      callChannelId,
      occupancy,
      live,
      calls,
      names,
      open,
    ],
  );
}
