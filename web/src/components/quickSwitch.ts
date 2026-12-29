// What the quick switcher (Strg+K) offers and in which order, apart from
// the DOM so it can be tested in node.

import type { DmCandidate } from "../dms/people.ts";
import type { Conversation } from "../dms/types.ts";
import type { Friend } from "../friends/types.ts";
import type { Badge } from "../messages/notifyLevel.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { parseInvite, type ForeignInvite } from "../servers/inviteCode.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { isPendingId } from "../servers/pendingId.ts";
import { channelOrder } from "../servers/rows.ts";
import { translate } from "../i18n/catalog.ts";
import { friends as friendTexts } from "../i18n/catalogs/friends.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { settingsFound, type SettingsPlace } from "../pages/settingsSearch.ts";
import { presenceOf, type PresenceMap } from "../ws/live.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { personName } from "./personName.ts";
import { conversationName, otherMembers } from "../dms/group.ts";

export type SwitchTarget =
  | { kind: "server"; serverId: string }
  | { kind: "channel"; serverId: string; channelId: string }
  | { kind: "dm"; channelId: string }
  /** Someone without a listed direct message: it opens or starts (GEL-200). */
  | { kind: "person"; userId: string }
  | ({ kind: "setting" } & SettingsPlace)
  /** "Alles als gelesen markieren" (GEL-225). */
  | { kind: "markEverythingRead" }
  /** The invite page of this instance, which shows the server first. */
  | { kind: "invite"; code: string }
  /** The page of a template link (GEL-142). */
  | { kind: "template"; code: string }
  | { kind: "foreignInvite"; invite: ForeignInvite };

export type SwitchEntry = {
  id: string;
  kind:
    | "server"
    | "text"
    | "voice"
    | "forum"
    | "media"
    /** A forum post the user follows (GEL-272). */
    | "post"
    | "dm"
    | "person"
    | "setting"
    | "action"
    | "invite"
    | "external";
  label: string;
  /** Where it is: the server of a channel, the forum of a post, a server a
   *  person shares, the area of a setting. */
  detail: string | null;
  target: SwitchTarget;
  badge: Badge;
  /** A direct message's or a person's picture, a group's first other
   *  member's, or a server's icon. */
  avatar?: string | null;
  /** A direct message's other person or the person, for their presence. */
  peerId?: string;
  /** The status the friend list gives a person of no shared server. */
  status?: PresenceStatus;
  /** Someone's other names, which find them too: the account's where
   * `label` is the viewer's nickname (GEL-313), the username, their
   * nicknames in servers (GEL-91). */
  aliases?: readonly string[];
  /** Words that find a setting, separated by commas. */
  keywords?: string;
};

/** Listed at a time. */
const SHOWN = 50;

const NO_BADGE: Badge = { count: 0, dot: false };

/**
 * Every server, the channels and followed posts of the servers whose details
 * are loaded and every direct message. The conversation or server overview open right now is
 * left out, a conversation also from its server's badge.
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
  people = [],
  reads = [],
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
  /** Whose other names find their direct message. */
  people?: readonly DmCandidate[];
  /** The unread rows, for the posts the user follows. */
  reads?: readonly ReadState[];
}): SwitchEntry[] {
  const entries: SwitchEntry[] = [];
  const otherNames = new Map(people.map((one) => [one.id, one.otherNames]));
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
            aliases: [
              personName(dm.peer),
              ...(otherNames.get(dm.peer.id) ?? []),
            ],
            avatar: dm.peer.avatar_url,
            peerId: dm.peer.id,
          }
        : {
            ...shared,
            avatar: otherMembers(dm, viewer)[0]?.avatar_url ?? null,
          },
    );
  }
  for (const row of reads.toSorted(
    (a, b) => (b.latest_order ?? 0) - (a.latest_order ?? 0),
  )) {
    if (row.forum_id === undefined || row.channel_id === current) continue;
    const detail = details.find((server) => server.id === row.server_id);
    const forum = detail?.channels.find((one) => one.id === row.forum_id);
    if (!detail || !forum || row.title === undefined) continue;
    // A title someone wrote waits for the forum's content notice (GEL-264).
    const title = contentNotice(detail, forum.id) ? "" : row.title;
    entries.push({
      id: `channel:${row.channel_id}`,
      kind: "post",
      // A media channel's post may have no title (GEL-276).
      label: title || forum.name,
      detail: forum.name,
      target: {
        kind: "channel",
        serverId: forum.server_id,
        channelId: row.channel_id,
      },
      badge: badges.get(row.channel_id) ?? NO_BADGE,
    });
  }
  for (const server of servers) {
    const detail = details.find((row) => row.id === server.id);
    let count = 0;
    let dot = false;
    for (const channel of detail ? channelOrder(detail) : []) {
      if (channel.id === current) continue;
      const badge = badges.get(channel.id) ?? NO_BADGE;
      count += badge.count;
      dot ||= badge.dot;
      if (isPendingId(channel.id)) continue;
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
 * The people without a listed direct message (GEL-200), as the switcher
 * lists them: friends first, then by name. Whom the viewer blocks is left
 * out; the server does not say who blocks the viewer (#619).
 */
export function personEntries({
  people,
  friends,
  blocked,
  nicknames,
}: {
  people: readonly DmCandidate[];
  friends: readonly Friend[];
  blocked: ReadonlySet<string>;
  nicknames: ReadonlyMap<string, string>;
}): SwitchEntry[] {
  const statuses = new Map(
    friends.map(({ user, status }) => [user.id, status]),
  );
  return people
    .filter((person) => person.dmId === null && !blocked.has(person.id))
    .map((person) => ({
      id: `person:${person.id}`,
      kind: "person",
      label: nicknames.get(person.id) ?? person.name,
      detail: person.friend
        ? translate(friendTexts, "newMessage.friend")
        : (person.servers[0] ?? null),
      target: { kind: "person", userId: person.id },
      badge: NO_BADGE,
      avatar: person.avatar_url,
      peerId: person.id,
      aliases: [person.name, ...person.otherNames],
      // Where a server is shared its live presence counts, not the list's.
      status: person.servers.length === 0 ? statuses.get(person.id) : undefined,
    }));
}

/** The settings of the areas listed for this person (GEL-200). */
export function settingEntries(feedback: boolean): SwitchEntry[] {
  return settingsFound(feedback).map(
    ({ id, label, detail, keywords, place }) => ({
      id: `setting:${id}`,
      kind: "setting",
      label,
      detail,
      target: { kind: "setting", ...place },
      badge: NO_BADGE,
      keywords,
    }),
  );
}

/**
 * The status a person's entry shows: the one their direct message lists
 * (GEL-164), without one what any shared server says. `null` for everything
 * that is not a person.
 */
export function entryPresence(
  byServer: Record<string, PresenceMap>,
  entry: SwitchEntry,
): PresenceStatus | null {
  if (entry.target.kind === "person") {
    const { userId } = entry.target;
    const shared = Object.values(byServer).find((map) => map[userId]);
    return shared?.[userId] ?? entry.status ?? "x";
  }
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

/** How well an entry matches: by its name, a person also by their other
 * names. A setting takes no letters with gaps, which some word nearly always
 * has; the start of one of its keywords counts as the start of a word. */
function entryScore(entry: SwitchEntry, query: string): number | null {
  const names = [entry.label, ...(entry.aliases ?? [])];
  const scores = names.flatMap((name) => matchScore(query, name) ?? []);
  if (entry.kind !== "setting")
    return scores.length > 0 ? Math.max(...scores) : null;
  const byKeyword = matchScore(query, entry.keywords ?? "") ?? 0;
  const best = Math.max(scores[0] ?? 0, byKeyword >= 3 ? 3 : 0);
  return best >= 2 ? best : null;
}

/**
 * The entries that match, best first; unread ones lead among equals, so
 * the empty query lists what is new. At most `limit`.
 */
export function rankEntries<Entry extends SwitchEntry>(
  entries: readonly Entry[],
  query: string,
  limit = SHOWN,
): Entry[] {
  return entries
    .flatMap((entry, index) => {
      const score = entryScore(entry, query);
      return score === null ? [] : [{ entry, score, index }];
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
const PREFIXES: ReadonlyMap<string, readonly SwitchEntry["kind"][]> = new Map([
  ["#", ["text", "forum", "media", "post"]],
  ["!", ["voice"]],
  ["*", ["server"]],
  ["@", ["dm", "person"]],
]);

/** People without a direct message a word lists; "@" lists more. */
const PEOPLE_SHOWN = 10;

/** `ranked` with at most `PEOPLE_SHOWN` people. */
function fewPeople(ranked: readonly SwitchEntry[]): SwitchEntry[] {
  let people = 0;
  return ranked.filter(
    ({ kind }) => kind !== "person" || ++people <= PEOPLE_SHOWN,
  );
}

/** What the empty query lists: people and settings come with a word. */
const isPlace = ({ kind }: SwitchEntry) =>
  kind !== "person" && kind !== "setting";

/** Recent places the empty query lists. */
const RECENT_SHOWN = 8;

/**
 * The entries while nothing is typed: what is unread, then "Alles als gelesen
 * markieren", the places opened last and the rest as it comes. Without an
 * unread mark (what is unread is open or muted) the recent places lead, or
 * the first of the rest, and the action follows them: Enter never marks
 * everything read while there is a place to open (GEL-734).
 */
function unsearched(
  entries: readonly SwitchEntry[],
  recent: readonly string[],
  limit = SHOWN,
): SwitchEntry[] {
  const action = entries.filter((entry) => entry.kind === "action");
  const places = entries.filter((entry) => entry.kind !== "action");
  const unread = rankEntries(
    places.filter((entry) => unreadRank(entry.badge) > 0),
    "",
    limit - action.length,
  );
  const visited = recent
    .flatMap(
      (id) =>
        places.find(
          ({ target, badge }) =>
            "channelId" in target &&
            target.channelId === id &&
            unreadRank(badge) === 0,
        ) ?? [],
    )
    .slice(0, RECENT_SHOWN);
  const lead =
    [unread, visited].find((some) => some.length > 0) ?? places.slice(0, 1);
  return [...new Set([...lead, ...action, ...visited, ...places])].slice(
    0,
    limit,
  );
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
  const kinds = PREFIXES.get(query.charAt(0));
  const text = kinds ? query.slice(1) : query;
  const listed = kinds
    ? entries.filter(({ kind }) => kinds.includes(kind))
    : entries;
  const ranked = !text.trim()
    ? unsearched(kinds ? listed : listed.filter(isPlace), recent)
    : kinds
      ? rankEntries(listed, text)
      : fewPeople(rankEntries(listed, text, Infinity)).slice(0, SHOWN);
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
