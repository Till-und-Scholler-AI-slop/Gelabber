// Mentions (issue #241). On the wire a user is `<@user-id>` and a role
// `<@&role-id>` (GEL-107), so a rename does not break old messages; the
// composer shows `@Name` and swaps both ways. `@everyone` (all members) and
// `@here` (members online) stay as written. The server decides who is
// mentioned (backend/api/src/messages/mentions.rs) and sends the result with
// the message as `mentions` / `mention_everyone` / `mention_roles`. A
// channel is `<#channel-id>` on the wire and `#name` in the composer
// (GEL-338); it mentions nobody. A server's own emoji is `<:name:id>` and
// `:name:` (GEL-349, serverEmoji.ts).
import { formatMoment } from "../components/messageTime.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { memberPicture } from "../people/displayName.ts";
import { folded } from "../people/nameSearch.ts";
import type {
  Member,
  RoleColor,
  ServerDetail,
  ServerEmoji,
} from "../servers/types.ts";
import { codeSpanEnd, linkLengthAt, proseSpans } from "./markdown.ts";
import { emojiToken } from "./serverEmoji.ts";
import type { Typed } from "./typed.ts";
import type { Message } from "./types.ts";

export type MentionMember = {
  id: string;
  name: string;
  /** For the suggestions: what tells two people of one name apart. */
  username?: string;
  avatar_url?: string | null;
  bot?: boolean;
  /** The name the viewer sees for them where it is not `name`: their
   * nickname for them (GEL-313) or, in a server, theirs there (GEL-91).
   * The suggestions find them by it too, and still insert `name`. */
  nickname?: string;
};
/** A channel a `#name` can name. */
export type LinkedChannel = { id: string; name: string };

/** A server role as mentions use it (GEL-107). */
export type MentionRole = {
  id: string;
  name: string;
  color: RoleColor;
  /** Anyone may mention it; else only who may use `@everyone`. */
  mentionable: boolean;
  /** The members holding it, by user id. */
  holders: readonly string[];
};

/** People a name or a token can mean. `partial`: more of them are still on
 * their way (`useOpenServer`), so who is not in it is not unknown. */
export type MentionMembers = readonly MentionMember[] & {
  readonly partial?: boolean;
  /** Their list failed to come: what is typed goes out without it. */
  readonly overdue?: boolean;
  /** Who the names in one draft can mean, asked for meanwhile: those found
   * are in the list. */
  readonly named?: NamedAnswer;
};

/** The server's answer for the draft `text`: how many members the server
 * has, or null where it gave none. */
export type NamedAnswer = { text: string; memberCount: number | null };

/** A server's members for mentions, with their pictures there. */
export const mentionMembers = (
  members: readonly Member[],
  waiting?: Pick<MentionMembers, "overdue" | "named">,
): MentionMembers => {
  const list = members.map((member) => ({
    id: member.user_id,
    name: member.name,
    username: member.username,
    avatar_url: memberPicture(member),
    bot: member.bot,
  }));
  return waiting ? Object.assign(list, { partial: true, ...waiting }) : list;
};

/** What follows each `@` of a draft that `toWire` could take for a name, as
 * long as the longest name: whoever is named has one of these begin with
 * their name. */
export const textsAfterAt = (text: string): string[] => [
  ...new Set(
    [...text.matchAll(/(^|[^\p{L}\p{N}_@-])@(?=([^\n]{1,64}))/gu)].map(
      (match) => match[2],
    ),
  ),
];

/** In place of the name of someone who is not in `members`. */
export const unnamed = (members: MentionMembers): string =>
  members.partial ? "…" : translate(chat, "mention.unknown");

/** The server's roles for mentions. */
export function mentionRoles(
  server: Pick<ServerDetail, "roles" | "members">,
): MentionRole[] {
  return server.roles.map((role) => ({
    id: role.id,
    name: role.name,
    color: role.color,
    mentionable: role.mentionable,
    holders: server.members
      .filter((m) => m.role_ids.includes(role.id))
      .map((m) => m.user_id),
  }));
}

const indexes = new WeakMap<object, ReadonlyMap<string, unknown>>();

/** `list` by id in lower case, made once per list and shared: every message
 * row looks people up in the same thousands of members. A list is replaced
 * when it changes, never changed in place. */
export function byId<T extends { id: string }>(
  list: readonly T[],
): ReadonlyMap<string, T> {
  const known = indexes.get(list) as ReadonlyMap<string, T> | undefined;
  if (known) return known;
  const index = new Map(list.map((one) => [one.id.toLowerCase(), one]));
  indexes.set(list, index);
  return index;
}

/** `<@id>` of a user, `<@&id>` of a role. */
const TOKEN =
  /<@(&?)([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/gi;
/** `TOKEN`, or `<#id>` of a channel. */
const NAMED =
  /<(@&?|#)([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/gi;
const TIME = /<t:(-?\d{1,12})(?::[tTdDfFR])?>/g;
const EMOJI =
  /<:([a-z0-9_]{2,32}):([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/gi;
/** Behind this a `:name:` is text, not an emoji: a word ("12:30:45") or
 * another colon ("std::ring::x"). */
export const BLOCKS_EMOJI_CODE = /[\p{L}\p{N}_:]$/u;
const KEYWORD = /(^|[^\p{L}\p{N}_@/-])@(everyone|here)(?![\p{L}\p{N}_@-])/gu;

/** Where `content` has tokens, as `[start, end)` pairs: each is shown as one
 * piece with another text. */
export function tokenSpans(content: string): [number, number][] {
  return [NAMED, TIME, EMOJI].flatMap((token) =>
    [...content.matchAll(token)].map(({ 0: text, index }): [number, number] => [
      index,
      index + text.length,
    ]),
  );
}

/** Whether the message mentions `me`, as the server resolved it. */
export function mentionsMe(
  message: Pick<Message, "mentions" | "mention_everyone">,
  me: string | undefined,
): boolean {
  if (!me) return false;
  return Boolean(message.mention_everyone || message.mentions.includes(me));
}

/** Whether the message counts as a mention of `me` for notifications
 * (GEL-207). Where `me` ignores `@everyone` and `@here` in its server
 * (`ignoreCrowd`), only a message that names `me` personally does: by
 * `<@me>` in its text, by one of `myRoles` among its role mentions, or as
 * a reply to a message of mine (GEL-228). The
 * server counts and pushes by the same rule (`names_personally`).
 * `myRoles` undefined: the server's members are not known here, and a
 * role mention that reached `me` counts. */
export function countsAsMention(
  message: Pick<
    Message,
    "content" | "mentions" | "mention_everyone" | "mention_roles" | "reply"
  >,
  me: string | undefined,
  ignoreCrowd: boolean,
  myRoles: readonly string[] | undefined,
): boolean {
  if (!ignoreCrowd) return mentionsMe(message, me);
  if (!me || !message.mentions.includes(me)) return false;
  if (message.content.toLowerCase().includes(`<@${me.toLowerCase()}>`))
    return true;
  if (message.reply?.author?.id === me) return true;
  const roles = message.mention_roles ?? [];
  return myRoles
    ? roles.some((role) => myRoles.includes(role))
    : roles.length > 0;
}

export type TextPart =
  | { kind: "text"; text: string }
  | { kind: "user"; id: string; name: string | null }
  | { kind: "role"; id: string; name: string | null }
  | { kind: "everyone" | "here" };

/** Message text split into plain runs and mentions, for rendering. Code
 * (between backticks) and links are left alone, as the server does. */
export function splitMentions(
  content: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[] = [],
): TextPart[] {
  const parts: TextPart[] = [];
  const pushText = (text: string) => {
    if (!text) return;
    const last = parts[parts.length - 1];
    if (last?.kind === "text") last.text += text;
    else parts.push({ kind: "text", text });
  };
  const prose = (text: string) => {
    const links = linkSpans(text);
    let at = 0;
    for (const match of text.matchAll(
      new RegExp(`${TOKEN.source}|${KEYWORD.source}`, "giu"),
    )) {
      const index = match.index ?? 0;
      // Escaped with a backslash (`\<@id>`, `\@here`): text, as the
      // server reads it. The keyword match starts one character early.
      const start = match[2] ? index : index + (match[3]?.length ?? 0);
      if (/(^|[^\\])(\\\\)*\\$/.test(text.slice(0, start))) continue;
      // Inside a link (`https://x.org/?q=@here`): part of the link.
      if (links.some(([from, to]) => start >= from && start < to)) continue;
      if (match[2]) {
        pushText(text.slice(at, index));
        const id = match[2].toLowerCase();
        parts.push(
          match[1]
            ? { kind: "role", id, name: byId(roles).get(id)?.name ?? null }
            : { kind: "user", id, name: byId(members).get(id)?.name ?? null },
        );
      } else {
        // The keyword alternative also matched the character before it.
        const lead = match[3] ?? "";
        pushText(text.slice(at, index) + lead);
        parts.push({ kind: match[4] as "everyone" | "here" });
      }
      at = index + match[0].length;
    }
    pushText(text.slice(at));
  };
  for (const [index, segment] of codeSegments(content).entries()) {
    if (index % 2) pushText(segment);
    else prose(segment);
  }
  return parts;
}

/** Where `text` has links, as `[start, end)` pairs. */
function linkSpans(text: string): [number, number][] {
  const spans: [number, number][] = [];
  for (let i = 0; i < text.length;) {
    const length = linkLengthAt(text, i);
    if (length) spans.push([i, i + length]);
    i += length || 1;
  }
  return spans;
}

/** Alternating prose and code: even entries are prose, odd ones code with
 * their backticks. An unclosed backtick run is prose. Ends as on the server
 * (`prose` in backend/api/src/previews/urls.rs), which decides who is told:
 * a block at the next three backticks, a span at a run of its own length. */
function codeSegments(content: string): string[] {
  const out: string[] = [];
  let prose = "";
  let rest = content;
  for (;;) {
    const start = rest.indexOf("`");
    if (start < 0) break;
    const run = /^`+/.exec(rest.slice(start))![0].length;
    const block = run >= 3 ? rest.indexOf("```", start + 3) : -1;
    const end = block < 0 ? codeSpanEnd(rest, start, run) : block + 3;
    if (end < 0) {
      prose += rest.slice(0, start + run);
      rest = rest.slice(start + run);
      continue;
    }
    out.push(prose + rest.slice(0, start));
    out.push(rest.slice(start, end));
    prose = "";
    rest = rest.slice(end);
  }
  out.push(prose + rest);
  return out;
}

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** What the composer shows for a token, by the `kind` and `id` that `NAMED`
 * matches: `@Name` for `<@id>` and `<@&id>`, `#name` for `<#id>`. */
function tokenName(
  kind: string,
  id: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[],
  channels: readonly LinkedChannel[],
): string | undefined {
  const list = kind === "#" ? channels : kind === "@&" ? roles : members;
  const named = byId<{ id: string; name: string }>(list).get(id.toLowerCase());
  return named && `${kind === "#" ? "#" : "@"}${named.name}`;
}

const emojiNames = (emoji: readonly ServerEmoji[]) =>
  new Map(emoji.map(({ id, name }) => [id, `:${name}:`]));

/** What the composer shows: `@Name` for every token of a known member or
 * role, `#name` for a known channel, `:name:` for one of `emoji` unless it
 * would be sent as text there. */
export function fromWire(
  content: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[] = [],
  channels: readonly LinkedChannel[] = [],
  emoji: readonly ServerEmoji[] = [],
): string {
  const codes = emojiNames(emoji);
  return content
    .replace(
      NAMED,
      (token, kind: string, id: string) =>
        tokenName(kind, id, members, roles, channels) ?? token,
    )
    .replace(EMOJI, (token, _, id: string, at: number, text: string) =>
      BLOCKS_EMOJI_CODE.test(text.slice(0, at))
        ? token
        : (codes.get(id.toLowerCase()) ?? token),
    );
}

/** `content` with the tokens of the server's own `emoji` as a pick writes
 * them today: an emoji renamed since is the same one. */
export function emojiOfToday(
  content: string,
  emoji: readonly ServerEmoji[],
): string {
  const tokens = new Map(emoji.map((own) => [own.id, emojiToken(own)]));
  return content.replace(
    EMOJI,
    (token, _, id: string) => tokens.get(id.toLowerCase()) ?? token,
  );
}

/** Every emoji of a server in `content` as `:name:`, under its name of today
 * where it is in `emoji`. */
export function readableEmoji(
  content: string,
  emoji: readonly ServerEmoji[],
): string {
  const codes = emojiNames(emoji);
  return content.replace(
    EMOJI,
    (_, name: string, id: string) => codes.get(id.toLowerCase()) ?? `:${name}:`,
  );
}

/** Text for a preview or a notification: every token as `@Name`, one
 * of somebody no longer around as "@Unbekannt", of a role no longer there
 * as "@unbekannte Rolle"; a channel as `#name`, one the reader does not
 * see as "#unbekannter Kanal", a time in the reader's time zone, and a
 * server's own emoji as `readableEmoji` does. */
export function readableMentions(
  content: string,
  members: MentionMembers,
  roles: readonly MentionMember[] = [],
  channels: readonly LinkedChannel[] = [],
  emoji: readonly ServerEmoji[] = [],
): string {
  return readableEmoji(content, emoji)
    .replace(TIME, (_, at: string) => formatMoment(Number(at), "f"))
    .replace(NAMED, (_, kind: string, id: string) => {
      const name = tokenName(kind, id, members, roles, channels);
      if (name) return name;
      if (kind === "#") return translate(chat, "channel.unknown");
      return `@${kind === "@&" ? translate(chat, "mention.unknownRole") : unnamed(members)}`;
    });
}

/** Who each `@Name` and which channel each `#name` of `content` names, from
 * its tokens: an edit keeps the person, role or channel it named even where
 * two share the name. */
export function namesIn(
  content: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[] = [],
  channels: readonly LinkedChannel[] = [],
): Map<string, string> {
  const picked = new Map<string, string>();
  for (const [, kind, id] of content.matchAll(NAMED)) {
    const name = tokenName(kind, id, members, roles, channels);
    if (name) picked.set(kind === "#" ? name : name.slice(1), id);
  }
  return picked;
}

/** What is sent: every `@Name` of a member or role becomes its token.
 * Longer names first, so `@Ada Lovelace` is not taken for `@Ada`. Code stays
 * as typed. `picked` names who was chosen from the suggestions for a name; a
 * name two share (members, or a member and a role) that nobody picked stays
 * text rather than mention the wrong one. A member or role called
 * "everyone" or "here" never hides the keyword. `#name` of a channel goes
 * the same way, picked as `#name`. */
export function toWire(
  text: string,
  members: readonly MentionMember[],
  roles?: readonly MentionMember[],
  picked?: ReadonlyMap<string, string>,
  channels?: readonly LinkedChannel[],
): string {
  return withTokens(text, namedIn(text, members, roles, picked, channels));
}

/** An `@Name` or `#name` at `[from, to)` of a draft that is sent as
 * `token`. */
export type Named = { from: number; to: number; token: string };

/** The names `toWire` sends as tokens, in order. */
export function namedIn(
  text: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[] = [],
  picked: ReadonlyMap<string, string> = new Map(),
  channels: readonly LinkedChannel[] = [],
): Named[] {
  const people = peopleIn(text, members, roles, picked);
  // A channel is looked for beside their tokens: no mark in a name counts.
  const wire = withTokens(text, people);
  const named: Named[] = [];
  let next = 0;
  let shift = 0;
  for (const { from, to, token } of channelsIn(wire, channels, picked)) {
    while (next < people.length && people[next].from + shift < from) {
      const person = people[next++];
      shift += person.token.length - (person.to - person.from);
      named.push(person);
    }
    named.push({ from: from - shift, to: to - shift, token });
  }
  return [...named, ...people.slice(next)];
}

/** `text` with each name as its token. */
export function withTokens(text: string, named: readonly Named[]): string {
  let out = "";
  let at = 0;
  for (const { from, to, token } of named) {
    out += text.slice(at, from) + token;
    at = to;
  }
  return out + text.slice(at);
}

function peopleIn(
  text: string,
  members: readonly MentionMember[],
  roles: readonly MentionMember[],
  picked: ReadonlyMap<string, string>,
): Named[] {
  if (!text.includes("@")) return [];
  const named = [
    ...members.map((m) => ({ ...m, token: `<@${m.id}>` })),
    ...roles.map((r) => ({ ...r, token: `<@&${r.id}>` })),
  ]
    .filter((m) => m.name.trim())
    .filter((m) => !/^(everyone|here)$/i.test(m.name))
    .sort((a, b) => b.name.length - a.name.length);
  if (!named.length) return [];
  const pattern = new RegExp(
    `(^|[^\\p{L}\\p{N}_@-])@(${named.map((m) => escape(m.name)).join("|")})(?![\\p{L}\\p{N}_-])`,
    "gu",
  );
  const byName = new Map<string, string | null>();
  for (const entry of named) {
    // Seen before: the name is ambiguous.
    byName.set(entry.name, byName.has(entry.name) ? null : entry.token);
  }
  for (const [name, id] of picked) {
    const entry = named.find((m) => m.id === id && m.name === name);
    if (entry) byName.set(name, entry.token);
  }
  const found: Named[] = [];
  let at = 0;
  for (const [index, segment] of codeSegments(text).entries()) {
    if (index % 2 === 0)
      for (const match of segment.matchAll(pattern)) {
        const token = byName.get(match[2]);
        const from = at + match.index + match[1].length;
        const to = at + match.index + match[0].length;
        if (token) found.push({ from, to, token });
      }
    at += segment.length;
  }
  return found;
}

/** Every `#name` of a channel, in prose only: the `#name` at the end of an
 * address stays part of it. */
function channelsIn(
  text: string,
  channels: readonly LinkedChannel[],
  picked: ReadonlyMap<string, string>,
): Named[] {
  if (!text.includes("#")) return [];
  const named = channels
    .filter((c) => c.name.trim())
    .sort((a, b) => b.name.length - a.name.length);
  if (!named.length) return [];
  const pattern = new RegExp(
    `(^|[^\\p{L}\\p{N}_#&/<-])#(${named.map((c) => escape(c.name)).join("|")})(?![\\p{L}\\p{N}_-])`,
    "gu",
  );
  const spans = proseSpans(text);
  const found: Named[] = [];
  for (const match of text.matchAll(pattern)) {
    const [whole, lead, name] = match;
    const from = match.index + lead.length;
    const to = match.index + whole.length;
    if (!spans.some(([start, end]) => from >= start && to <= end)) continue;
    const same = named.filter((c) => c.name === name);
    const channel =
      same.find((c) => c.id === picked.get(`#${name}`)) ??
      (same.length === 1 ? same[0] : null);
    if (channel) found.push({ from, to, token: `<#${channel.id}>` });
  }
  return found;
}

/** The `@…` being typed at the caret, if any: where it starts and what
 * follows the `@` so far. */
export function mentionAt(text: string, caret: number): Typed | null {
  const before = text.slice(0, caret);
  const match = /(^|[\s(])@([^\s@]{0,32})$/u.exec(before);
  if (!match) return null;
  return { start: caret - match[2].length - 1, query: match[2] };
}

export type Suggestion =
  | {
      kind: "user";
      id: string;
      name: string;
      avatar_url: string | null;
      /** Only where another member has the same name. */
      username?: string;
      /** The name the viewer sees for them, where it is not `name`. */
      nickname?: string;
      bot?: boolean;
    }
  | { kind: "role"; id: string; name: string; color: RoleColor }
  | { kind: "everyone" | "here" };

/** Names that start with the query first, then those that contain it. A
 * nickname and a username count as a name; case and accents do not. */
export function matching<
  T extends { name: string; nickname?: string; username?: string },
>(query: string, list: readonly T[]): T[] {
  const q = folded(query);
  const names = (m: T) =>
    [m.name, m.nickname ?? "", m.username ?? ""].map(folded);
  const starts = list.filter((m) =>
    names(m).some((name) => name.startsWith(q)),
  );
  const contains = list.filter(
    (m) =>
      !starts.includes(m) &&
      names(m).some((name) => name !== "" && name.includes(q)),
  );
  return [...starts, ...contains];
}

/** Members, then roles, then `@everyone` / `@here`. `keywords`: the author
 * may use `@everyone` / `@here`, and so mention every role; otherwise only
 * roles anyone may mention are offered (GEL-107). */
export function mentionSuggestions(
  query: string,
  members: readonly MentionMember[],
  options: {
    me?: string;
    keywords: boolean;
    roles?: readonly MentionRole[];
    /** At most this many, 8 without it. */
    limit?: number;
  },
): Suggestion[] {
  const q = query.toLocaleLowerCase();
  const limit = options.limit ?? 8;
  const shared = (member: MentionMember) =>
    members.some((m) => m.id !== member.id && m.name === member.name);
  const users = matching(
    query,
    members.filter((m) => m.id !== options.me),
  )
    .slice(0, limit)
    .map((m): Suggestion => ({
      kind: "user",
      id: m.id,
      name: m.name,
      avatar_url: m.avatar_url ?? null,
      username: shared(m) ? m.username : undefined,
      nickname: m.nickname,
      bot: m.bot,
    }));
  const roles: Suggestion[] = matching(
    query,
    (options.roles ?? []).filter((r) => r.mentionable || options.keywords),
  ).map((r) => ({ kind: "role", id: r.id, name: r.name, color: r.color }));
  const keywords: Suggestion[] = options.keywords
    ? (["everyone", "here"] as const)
        .filter((word) => word.startsWith(q))
        .map((kind) => ({ kind }))
    : [];
  return [...users, ...roles, ...keywords].slice(0, limit);
}
