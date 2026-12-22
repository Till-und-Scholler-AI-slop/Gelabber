// What the quick switcher (Strg+K) offers and in which order, apart from
// the DOM so it can be tested in node.

import type { Conversation } from "../dms/types.ts";
import type { Badge } from "../messages/notifyLevel.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { parseInvite, type ForeignInvite } from "../servers/inviteCode.ts";
import { channelOrder } from "../servers/rows.ts";
import { translate } from "../i18n/catalog.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { presenceOf, type PresenceMap } from "../ws/live.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { personName } from "./personName.ts";
import { conversationName, otherMembers } from "../dms/group.ts";

export type SwitchTarget =
  | { kind: "server"; serverId: string }
  | { kind: "channel"; serverId: string; channelId: string }
  | { kind: "dm"; channelId: string }
  /** "Alles als gelesen markieren" (GEL-225). */
  | { kind: "markEverythingRead" }
  /** The invite page of this instance, which shows the server first. */
  | { kind: "invite"; code: string }
  /** The page of a template link (GEL-142). */
  | { kind: "template"; code: string }
  | { kind: "foreignInvite"; invite: ForeignInvite };

export type SwitchEntry = {
  id: string;
  kind: "server" | "text" | "voice" | "dm" | "action" | "invite" | "external";
  label: string;
  /** Where it is: the server of a channel. */
  detail: string | null;
  target: SwitchTarget;
  badge: Badge;
  /** A direct message's picture, a group's first other member's, or a
   *  server's icon. */
  avatar?: string | null;
  /** A direct message's other person, for their presence. */
  peerId?: string;
  /** Found by this name too: the peer's account name where `label` is the
   * viewer's nickname for them (GEL-313). */
  alias?: string;
};

const NO_BADGE: Badge = { count: 0, dot: false };

/**
 * Every server, the channels of the servers whose details are loaded and
 * every direct message. The conversation or server overview open right now is
 * left out.
 */
export function switchEntries({
  servers,
  details,
  dms,
  badges,
  current,
  unread,
  viewer,
  nicknames = new Map(),
}: {
  servers: readonly Server[];
  details: readonly ServerDetail[];
  dms: readonly Conversation[];
  /** By channel id. */
  badges: ReadonlyMap<string, Badge>;
  /** The channel, direct message or server whose page is open. */
  current: string | undefined;
  /** Something to mark read. */
  unread: boolean;
  /** The signed-in user: a group without a name is named by its others. */
  viewer: string;
  /** The viewer's nicknames, by user id: a conversation is named by its
   * peer's. */
  nicknames?: ReadonlyMap<string, string>;
}): SwitchEntry[] {
  const entries: SwitchEntry[] = [];
  if (unread)
    entries.push({
      id: "action:markEverythingRead",
      kind: "action",
      label: translate(shell, "rowMenu.markEverythingRead"),
      detail: null,
      target: { kind: "markEverythingRead" },
      badge: NO_BADGE,
    });
  for (const dm of dms) {
    if (dm.id === current) continue;
    const shared = {
      id: `dm:${dm.id}`,
      kind: "dm",
      label: conversationName(dm, viewer, nicknames),
      detail: translate(shell, "switcher.dmDetail"),
      target: { kind: "dm", channelId: dm.id },
      badge: badges.get(dm.id) ?? NO_BADGE,
    } as const;
    entries.push(
      dm.kind === "dm"
        ? {
            ...shared,
            alias: personName(dm.peer),
            avatar: dm.peer.avatar_url,
            peerId: dm.peer.id,
          }
        : {
            ...shared,
            avatar: otherMembers(dm, viewer)[0]?.avatar_url ?? null,
          },
    );
  }
  for (const server of servers) {
    const detail = details.find((row) => row.id === server.id);
    let count = 0;
    let dot = false;
    for (const channel of detail ? channelOrder(detail) : []) {
      const badge = badges.get(channel.id) ?? NO_BADGE;
      count += badge.count;
      dot ||= badge.dot;
      if (channel.id === current || channel.id.startsWith("tmp:")) continue;
      entries.push({
        id: `channel:${channel.id}`,
        kind: channel.kind,
        label: channel.name,
        detail: server.name,
        target: { kind: "channel", serverId: server.id, channelId: channel.id },
        badge,
      });
    }
    if (server.id === current) continue;
    entries.push({
      id: `server:${server.id}`,
      kind: "server",
      label: server.name,
      detail: translate(shell, "switcher.serverDetail"),
      target: { kind: "server", serverId: server.id },
      badge: { count, dot },
      avatar: server.icon_url ?? null,
    });
  }
  return entries;
}

/**
 * The status a person's entry shows: the one their direct message lists
 * (GEL-164). `null` for everything that is not a person.
 */
export function entryPresence(
  byServer: Record<string, PresenceMap>,
  entry: SwitchEntry,
): PresenceStatus | null {
  if (entry.target.kind !== "dm" || entry.peerId === undefined) return null;
  return presenceOf(byServer, entry.target.channelId, entry.peerId);
}

/** Lower case, without accents and a leading "#" or "@". */
function normalise(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/^[#@]/, "")
    .trim();
}

/**
 * How well `label` matches `query`, higher is better, or `null`: the start
 * of the name beats the start of a word, which beats anywhere inside,
 * which beats the letters in order with gaps ("agm" finds "allgemein").
 */
export function matchScore(query: string, label: string): number | null {
  const q = normalise(query);
  const text = normalise(label);
  if (!q) return 0;
  if (text.startsWith(q)) return 4;
  if (new RegExp(`(?:^|[\\s_\\-.])${escape(q)}`).test(text)) return 3;
  if (text.includes(q)) return 2;
  let at = 0;
  for (const char of q) {
    at = text.indexOf(char, at);
    if (at < 0) return null;
    at += 1;
  }
  return 1;
}

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const unreadRank = (badge: Badge) => (badge.count > 0 ? 2 : badge.dot ? 1 : 0);

/**
 * The entries that match, best first; unread ones lead among equals, so
 * the empty query lists what is new. At most `limit`.
 */
export function rankEntries<Entry extends SwitchEntry>(
  entries: readonly Entry[],
  query: string,
  limit = 50,
): Entry[] {
  return entries
    .flatMap((entry, index) => {
      const scores = [entry.label, entry.alias ?? ""].flatMap((label) => {
        const score = label ? matchScore(query, label) : null;
        return score === null ? [] : [score];
      });
      if (scores.length === 0) return [];
      return [{ entry, score: Math.max(...scores), index }];
    })
    .sort(
      (a, b) =>
        b.score - a.score ||
        unreadRank(b.entry.badge) - unreadRank(a.entry.badge) ||
        b.entry.badge.count - a.entry.badge.count ||
        a.index - b.index,
    )
    .slice(0, limit)
    .map(({ entry }) => entry);
}

/** What a query's first character narrows the switcher to. */
const PREFIXES: ReadonlyMap<string, SwitchEntry["kind"]> = new Map([
  ["#", "text"],
  ["!", "voice"],
  ["*", "server"],
  ["@", "dm"],
]);

/** Recent places the empty query lists. */
const RECENT_SHOWN = 8;

/**
 * The entries while nothing is typed: "Alles als gelesen markieren" and what
 * is unread, then the places opened last, then the rest as it comes. Without
 * an unread mark (what is unread is muted) the last place leads and the
 * action follows the recent ones.
 */
function unsearched(
  entries: readonly SwitchEntry[],
  recent: readonly string[],
  limit = 50,
): SwitchEntry[] {
  const action = entries.filter((entry) => entry.kind === "action");
  const unread = rankEntries(
    entries.filter((entry) => unreadRank(entry.badge) > 0),
    "",
    limit,
  );
  const visited = recent
    .flatMap(
      (id) =>
        entries.find(
          ({ target, badge }) =>
            "channelId" in target &&
            target.channelId === id &&
            unreadRank(badge) === 0,
        ) ?? [],
    )
    .slice(0, RECENT_SHOWN);
  const lead =
    unread.length > 0
      ? [...action, ...unread, ...visited]
      : [...visited, ...action];
  return [...new Set([...lead, ...entries])].slice(0, limit);
}

/**
 * What the switcher lists for `query`: the entries that match and, for an
 * invite, the way to it. A link leads. A bare code comes last, as an
 * ordinary word of 12 letters can look like one. `recent` are the channels
 * opened last, newest first; `origin` is this app's own.
 */
export function switcherResults(
  entries: readonly SwitchEntry[],
  query: string,
  recent: readonly string[],
  origin: string,
): SwitchEntry[] {
  const kind = PREFIXES.get(query.charAt(0));
  const text = kind ? query.slice(1) : query;
  const listed = kind ? entries.filter((e) => e.kind === kind) : entries;
  const ranked = text.trim()
    ? rankEntries(listed, text)
    : unsearched(listed, recent);
  const parsed = parseInvite(query, origin);
  if ("code" in parsed) {
    const open: SwitchEntry = {
      id: "invite",
      kind: "invite",
      label: translate(shell, "switcher.openInvite"),
      detail: parsed.code,
      target: { kind: "invite", code: parsed.code },
      badge: NO_BADGE,
    };
    return query.includes("/") ? [open, ...ranked] : [...ranked, open];
  }
  if ("template" in parsed)
    return [
      {
        id: "template",
        kind: "invite",
        label: translate(shell, "switcher.openTemplate"),
        detail: parsed.template,
        target: { kind: "template", code: parsed.template },
        badge: NO_BADGE,
      },
      ...ranked,
    ];
  if (parsed.error !== "foreign" || !parsed.invite) return ranked;
  const { invite } = parsed;
  return [
    {
      id: "invite",
      kind: "external",
      label: translate(serverTexts, "join.openForeign", { host: invite.host }),
      detail: translate(serverTexts, "join.error.foreign"),
      target: { kind: "foreignInvite", invite },
      badge: NO_BADGE,
    },
    ...ranked,
  ];
}
