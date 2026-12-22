// The channel list with who sits in each voice channel below it: a row per
// person, or one row of avatars for a busy channel (GEL-165).

import { useMemo } from "react";
import { create } from "zustand";

import type { AvatarFrameFields } from "../auth/types.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { compareNames } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { sidebarRows, type Row, type SectionRow } from "../servers/rows.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import {
  EMPTY_LIVE,
  EMPTY_OCCUPANCY,
  useVoiceRoster,
  type LiveMap,
  type ServerCalls,
  type VoiceFlags,
} from "../voice/roster.ts";

/** Up to this many people a voice channel lists by name, and this many
 * avatars its compact row shows. */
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

/** A busy voice channel's own row: its avatars, or while `open` the button
 * over the names that folds them again. */
export type CrowdRow = {
  kind: "crowd";
  key: string;
  channelId: string;
  people: ParticipantRow[];
  open: boolean;
};

/** The status of a voice channel's call, under its name (GEL-162). */
export type StatusRow = { kind: "status"; key: string; text: string };

export type SidebarRow =
  Row | SectionRow | StatusRow | ParticipantRow | CrowdRow;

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

function withParticipants(
  rows: (Row | SectionRow)[],
  server: ServerDetail,
  occupancy: Record<string, VoiceFlags>,
  live: LiveMap,
  calls: ServerCalls | undefined,
  compact: boolean,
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
    if (!compact || inside.length <= CROWD_AVATARS) return [...head, ...inside];
    const crowd: CrowdRow = {
      kind: "crowd",
      key: `crowd:${channelId}`,
      channelId,
      // Lives first: they are what someone looks for.
      people: [...inside].sort((a, b) => Number(b.live) - Number(a.live)),
      open: open[channelId] === true,
    };
    return crowd.open ? [...head, crowd, ...inside] : [...head, crowd];
  });
}

/** The channel list's rows, with who sits in each voice channel. */
export function useSidebarRows(server: ServerDetail): SidebarRow[] {
  const live = useVoiceRoster((s) => s.live[server.id] ?? EMPTY_LIVE);
  const occupancy = useVoiceRoster(
    (s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY,
  );
  const calls = useVoiceRoster((s) => s.calls[server.id]);
  const compact = !useInterfacePreferences((s) => s.participantNames);
  const open = useOpenCrowds();
  // The voice heading in the rows is in the current language.
  const locale = useCurrentLocale();
  return useMemo(
    () =>
      withParticipants(
        sidebarRows(server),
        server,
        occupancy,
        live,
        calls,
        compact,
        open,
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see locale
    [server, occupancy, live, calls, compact, open, locale],
  );
}
