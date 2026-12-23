// What the API and the gateway hand over, checked against the types before
// the app keeps it (GEL-420). Every supported server sends these objects
// whole; one that lacks a field the types promise is a server bug, a cut
// answer or a broken frame. It is not patched with defaults: a row of a list
// is dropped and reported once, and a single object turns the request into
// an error. Otherwise one bad row reaches the renderer and takes the view
// with it.

import type {
  Mention,
  MentionPage,
  Message,
  MessagePage,
} from "../messages/types.ts";
import type { ForumTag, PostCard, PostPage } from "../forums/types.ts";
import type { Pin, Pins } from "../messages/pins.ts";
import type { ReadState } from "../messages/readState.ts";
import type { SharedKind, SharedPage } from "../messages/sharedLists.ts";
import type { ReadSync } from "../ws/protocol.ts";
import type {
  AuditEntry,
  AuditPage,
  Category,
  Channel,
  Layout,
  Member,
  MemberJoin,
  OwnTemplate,
  Rules,
  Server,
  ServerDetail,
  ServerRole,
  ServerStats,
  StarterLayout,
  TemplateLink,
  TemplatePreview,
} from "../servers/types.ts";
import { isJoinMode } from "../discover/rules.ts";
import { ApiError } from "./client.ts";
import {
  absentOr,
  count,
  countOrNull,
  flag,
  listOf,
  record,
  reportMalformed,
  text,
  textOrNull,
  texts,
  type Check,
  type Fields,
} from "./shapes.ts";

export { isUser, reportMalformed, resetMalformedReports } from "./shapes.ts";

const isVoice = (value: unknown) =>
  record(value) && count(value.duration_ms) && text(value.waveform);

export function isAttachment(value: unknown): boolean {
  return (
    record(value) &&
    text(value.id) &&
    text(value.filename) &&
    text(value.content_type) &&
    count(value.size) &&
    absentOr(value.voice, isVoice)
  );
}

function isReaction(value: unknown): boolean {
  return record(value) && text(value.emoji) && texts(value.user_ids);
}

function isPoll(value: unknown): boolean {
  return (
    record(value) &&
    listOf(
      value.answers,
      (answer) => record(answer) && text(answer.text) && count(answer.votes),
    ) &&
    flag(value.multiple) &&
    count(value.voters) &&
    text(value.ends_at) &&
    textOrNull(value.ended_at) &&
    absentOr(value.mine, (mine) => listOf(mine, count))
  );
}

const isAuthor = (value: unknown) =>
  record(value) &&
  text(value.id) &&
  text(value.name) &&
  textOrNull(value.avatar_url);

export const isMessage: Check<Message> = (value): value is Message =>
  record(value) &&
  text(value.id) &&
  text(value.channel_id) &&
  text(value.content) &&
  text(value.created_at) &&
  textOrNull(value.edited_at) &&
  isAuthor(value.author) &&
  listOf(value.attachments, isAttachment) &&
  listOf(value.reactions, isReaction) &&
  texts(value.mentions) &&
  flag(value.mention_everyone) &&
  absentOr(value.mention_roles, texts) &&
  absentOr(value.poll, isPoll) &&
  absentOr(
    value.system,
    (line) => record(line) && text(line.kind) && record(line.params),
  ) &&
  // Every message the server sends carries its revision, which orders it
  // against edits and events; only an unsent message lacks one, and that is
  // built here, never checked.
  count(value.revision) &&
  absentOr(value.created_order, count) &&
  absentOr(value.dropped_mentions, texts) &&
  absentOr(value.mentioned_now, texts);

/** A running pause of joins (GEL-157), or none. */
const isJoinsPauseOrNull = (value: unknown) =>
  value === null ||
  (record(value) && textOrNull(value.until) && flag(value.dms));

const isServerLevel = (value: unknown) =>
  value === "all" || value === "mentions";

const isRailFolder = (value: unknown) =>
  record(value) &&
  text(value.id) &&
  textOrNull(value.name) &&
  textOrNull(value.color);

export const isServer: Check<Server> = (value): value is Server =>
  record(value) &&
  text(value.id) &&
  text(value.name) &&
  text(value.owner_id) &&
  absentOr(value.icon_url, textOrNull) &&
  textOrNull(value.banner_url) &&
  text(value.description) &&
  text(value.created_at) &&
  text(value.role) &&
  texts(value.permissions) &&
  texts(value.member_permissions) &&
  flag(value.blocked) &&
  textOrNull(value.timeout_until) &&
  textOrNull(value.waiting_until) &&
  isJoinsPauseOrNull(value.joins_pause) &&
  isServerLevel(value.default_notify_level) &&
  textOrNull(value.afk_channel_id) &&
  count(value.afk_timeout_s) &&
  textOrNull(value.system_channel_id) &&
  flag(value.role_choice) &&
  flag(value.join_approval) &&
  textOrNull(value.join_request_prompt) &&
  flag(value.join_message_required) &&
  flag(value.needs_rules) &&
  absentOr(value.whiteboard, flag) &&
  absentOr(
    value.rail_folder,
    (folder) => folder === null || isRailFolder(folder),
  ) &&
  absentOr(value.stats_since, text) &&
  absentOr(value.adult, flag) &&
  absentOr(value.adult_notice, flag) &&
  absentOr(value.accent, textOrNull);

const isCategory: Check<Category> = (value): value is Category =>
  record(value) &&
  text(value.id) &&
  text(value.server_id) &&
  text(value.name) &&
  absentOr(value.starter_key, textOrNull) &&
  text(value.created_at) &&
  absentOr(value.limited, flag) &&
  absentOr(value.role_ids, texts) &&
  absentOr(value.send_limited, flag) &&
  absentOr(value.send_role_ids, texts);

export const isForumTag: Check<ForumTag> = (value): value is ForumTag =>
  record(value) &&
  text(value.id) &&
  text(value.name) &&
  textOrNull(value.emoji);

export const isPostCard: Check<PostCard> = (value): value is PostCard =>
  record(value) &&
  text(value.id) &&
  text(value.server_id) &&
  text(value.forum_id) &&
  text(value.title) &&
  isAuthor(value.author) &&
  text(value.created_at) &&
  text(value.last_activity_at) &&
  textOrNull(value.first_message_id) &&
  textOrNull(value.excerpt) &&
  count(value.files) &&
  texts(value.tag_ids) &&
  count(value.reply_count) &&
  flag(value.pinned) &&
  flag(value.closed) &&
  flag(value.following) &&
  count(value.unread_count) &&
  absentOr(value.media, (media) => listOf(media, isAttachment));

/** A page of a forum's posts with its whole cards. */
export function wholePostPage(value: unknown): PostPage {
  if (!record(value) || !absentOr(value.next, text))
    throw malformed("post page", value);
  return {
    pinned: wholeRows(value.pinned, isPostCard, "post"),
    posts: wholeRows(value.posts, isPostCard, "post"),
    next: value.next as string | undefined,
  };
}

export const isChannel: Check<Channel> = (value): value is Channel =>
  record(value) &&
  text(value.id) &&
  text(value.server_id) &&
  textOrNull(value.category_id) &&
  text(value.name) &&
  absentOr(value.starter_key, textOrNull) &&
  text(value.kind) &&
  text(value.created_at) &&
  flag(value.limited) &&
  texts(value.role_ids) &&
  absentOr(value.member_ids, texts) &&
  absentOr(value.send_limited, flag) &&
  absentOr(value.send_role_ids, texts) &&
  (value.user_limit === null || count(value.user_limit)) &&
  text(value.audio_quality) &&
  absentOr(value.topic, textOrNull) &&
  absentOr(value.content_warning, textOrNull) &&
  absentOr(value.tags, (tags) => listOf(tags, isForumTag)) &&
  absentOr(value.require_tag, flag);

export const isMember: Check<Member> = (value): value is Member =>
  record(value) &&
  text(value.user_id) &&
  text(value.name) &&
  text(value.username) &&
  textOrNull(value.avatar_url) &&
  text(value.joined_at) &&
  text(value.role) &&
  texts(value.role_ids) &&
  flag(value.deactivated) &&
  absentOr(value.status_text, textOrNull) &&
  absentOr(value.status_emoji, textOrNull) &&
  absentOr(value.accent_color, textOrNull) &&
  absentOr(value.avatar_decoration, textOrNull) &&
  absentOr(value.name_font, textOrNull) &&
  absentOr(value.name_color, textOrNull) &&
  absentOr(value.timeout_until, textOrNull) &&
  absentOr(value.nickname, textOrNull) &&
  absentOr(value.server_avatar_url, textOrNull);

const isInviter = (value: unknown) =>
  record(value) && text(value.id) && text(value.name);

export const isMemberJoin: Check<MemberJoin> = (value): value is MemberJoin =>
  record(value) &&
  text(value.user_id) &&
  (value.via === "invite"
    ? text(value.invite_code) &&
      (value.invited_by === null || isInviter(value.invited_by))
    : (value.via === "directory" ||
        value.via === "request" ||
        value.via === "created") &&
      value.invite_code === null &&
      value.invited_by === null);

const isRole: Check<ServerRole> = (value): value is ServerRole =>
  record(value) &&
  text(value.id) &&
  text(value.server_id) &&
  text(value.name) &&
  text(value.color) &&
  absentOr(value.color2, textOrNull) &&
  absentOr(value.icon, textOrNull) &&
  texts(value.permissions) &&
  count(value.position) &&
  flag(value.hoist) &&
  flag(value.mentionable) &&
  flag(value.self_assignable) &&
  textOrNull(value.description) &&
  text(value.created_at);

const isServerEmoji = (value: unknown) =>
  record(value) &&
  text(value.id) &&
  text(value.name) &&
  text(value.url) &&
  textOrNull(value.uploader_id) &&
  text(value.created_at);

const isWelcomeOrNull = (value: unknown) =>
  value === null ||
  (record(value) && text(value.text) && text(value.updated_at));

export const isRules: Check<Rules> = (value): value is Rules =>
  record(value) &&
  text(value.text) &&
  flag(value.required) &&
  count(value.version);

const isJoinModeOrNull = (value: unknown) =>
  value === null || isJoinMode(value);

const isRulesOrNull = (value: unknown) => value === null || isRules(value);

export const isServerDetail: Check<ServerDetail> = (
  value,
): value is ServerDetail =>
  isServer(value) &&
  listOf((value as Fields).categories, isCategory) &&
  listOf((value as Fields).channels, isChannel) &&
  listOf((value as Fields).members, isMember) &&
  listOf((value as Fields).roles, isRole) &&
  listOf((value as Fields).emoji, isServerEmoji) &&
  absentOr((value as Fields).channel_notices, texts) &&
  isWelcomeOrNull((value as Fields).welcome) &&
  isJoinModeOrNull((value as Fields).directory_join_mode) &&
  isRulesOrNull((value as Fields).rules) &&
  absentOr((value as Fields).forums, flag);

const isPlaces = (value: unknown) => value === null || listOf(value, count);

/** What a layout says of a category and of a channel alike. */
const isLayoutPlace = (value: unknown): value is Fields =>
  record(value) &&
  text(value.name) &&
  absentOr(value.starter_key, text) &&
  isPlaces(value.seen_by) &&
  isPlaces(value.talk_by);

const isLayout: Check<Layout> = (value): value is Layout =>
  record(value) &&
  listOf(
    value.roles,
    (role) =>
      record(role) &&
      text(role.name) &&
      text(role.color) &&
      textOrNull(role.icon) &&
      texts(role.permissions),
  ) &&
  listOf(value.categories, isLayoutPlace) &&
  listOf(
    value.channels,
    (channel) =>
      isLayoutPlace(channel) &&
      text(channel.kind) &&
      countOrNull(channel.category),
  );

export const isStarterLayout: Check<StarterLayout> = (
  value,
): value is StarterLayout =>
  record(value) && text(value.id) && text(value.name) && isLayout(value.layout);

export const isTemplateLink: Check<TemplateLink> = (
  value,
): value is TemplateLink =>
  record(value) &&
  text(value.code) &&
  text(value.created_at) &&
  text(value.updated_at);

export const isOwnTemplate: Check<OwnTemplate> = (
  value,
): value is OwnTemplate =>
  record(value) &&
  (value.template === null || isTemplateLink(value.template)) &&
  isLayout(value.layout);

const isBusyChannel = (value: unknown) =>
  record(value) && text(value.channel_id) && countOrNull(value.count);

export const isServerStats: Check<ServerStats> = (
  value,
): value is ServerStats =>
  record(value) &&
  text(value.since) &&
  listOf(
    value.weeks,
    (week) =>
      record(week) &&
      text(week.week) &&
      countOrNull(week.joins) &&
      countOrNull(week.leaves) &&
      countOrNull(week.requests) &&
      countOrNull(week.active_members),
  ) &&
  flag(value.takes_requests) &&
  listOf(value.text_channels, isBusyChannel) &&
  listOf(value.voice_channels, isBusyChannel);

export const isTemplatePreview: Check<TemplatePreview> = (
  value,
): value is TemplatePreview =>
  record(value) &&
  text(value.code) &&
  text(value.updated_at) &&
  isLayout(value.layout);

const isAuditPerson = (value: unknown) =>
  value === null ||
  (record(value) &&
    text(value.id) &&
    text(value.name) &&
    textOrNull(value.avatar_url));

const isAuditValue = (value: unknown) =>
  value === null || text(value) || count(value) || flag(value) || texts(value);

const isAuditChanges = (value: unknown) =>
  value === null ||
  (record(value) &&
    Object.values(value).every(
      (change) =>
        record(change) && isAuditValue(change.old) && isAuditValue(change.new),
    ));

const isAuditEntry: Check<AuditEntry> = (value): value is AuditEntry =>
  record(value) &&
  count(value.id) &&
  text(value.action) &&
  isAuditPerson(value.actor) &&
  isAuditPerson(value.user) &&
  (value.target === null ||
    (record(value.target) &&
      textOrNull(value.target.id) &&
      text(value.target.name))) &&
  isAuditChanges(value.changes) &&
  textOrNull(value.reason) &&
  text(value.created_at);

/** A page of the audit log with its whole entries; the others are
 *  reported and left out. */
export function wholeAuditPage(value: unknown): AuditPage {
  if (!record(value) || !countOrNull(value.next))
    throw malformed("audit page", value);
  return {
    entries: wholeRows(value.entries, isAuditEntry, "audit entry"),
    next: value.next as number | null,
  };
}

export const isReadSync: Check<ReadSync> = (value): value is ReadSync =>
  record(value) &&
  text(value.channel_id) &&
  textOrNull(value.server_id) &&
  textOrNull(value.read_message_id) &&
  textOrNull(value.read_at) &&
  countOrNull(value.read_order) &&
  text(value.membership_at) &&
  countOrNull(value.latest_order) &&
  count(value.unread_count) &&
  count(value.mention_count) &&
  absentOr(value.rewound, flag);

export const isReadState: Check<ReadState> = (value): value is ReadState =>
  isReadSync(value) &&
  absentOr((value as Fields).level, text) &&
  absentOr((value as Fields).muted, flag) &&
  absentOr((value as Fields).muted_until, textOrNull) &&
  absentOr((value as Fields).forum_id, text) &&
  absentOr((value as Fields).title, text) &&
  absentOr((value as Fields).following, flag) &&
  flag((value as Fields).suppress_everyone) &&
  absentOr((value as Fields).content_hidden, flag);

/** A page of messages with its whole rows; the others are reported and left
 *  out. */
export function wholePage(value: unknown): MessagePage {
  if (!record(value) || !flag(value.has_more))
    throw malformed("message page", value);
  const page: MessagePage = {
    ...(value as MessagePage),
    messages: wholeRows(value.messages, isMessage, "message"),
  };
  // Paging goes on from the oldest row the server sent, also when that row,
  // or every row, was left out (`encodeCursor` in messages/pages.ts).
  const oldest: unknown = (value.messages as unknown[])[0];
  if (page.older === undefined && record(oldest)) {
    if (text(oldest.created_at) && text(oldest.id))
      page.older = `${oldest.created_at}|${oldest.id}`;
  }
  return page;
}

const isPin: Check<Pin> = (value): value is Pin =>
  record(value) && isMessage(value.message) && text(value.pinned_at);

/** A conversation's pin list with its whole rows. */
export function wholePins(value: unknown): Pins {
  if (!record(value) || !flag(value.unseen)) throw malformed("pin list", value);
  return {
    pins: wholeRows(value.pins, isPin, "pin"),
    unseen: value.unseen,
  };
}

const isShared = (row: unknown) =>
  record(row) &&
  text(row.message_id) &&
  isAuthor(row.author) &&
  text(row.created_at);
const isSharedFile = (row: unknown) => isAttachment(row) && isShared(row);
const isSharedLink = (row: unknown) =>
  isShared(row) &&
  text((row as Fields).url) &&
  absentOr((row as Fields).title, text);

/** A page of what a conversation shared, with its whole rows. */
export function wholeSharedPage(value: unknown, kind: SharedKind): SharedPage {
  if (!record(value) || !absentOr(value.before, text))
    throw malformed("shared list", value);
  const links = kind === "links";
  return {
    rows: wholeRows(
      links ? value.links : value.files,
      (links ? isSharedLink : isSharedFile) as Check<
        SharedPage["rows"][number]
      >,
      links ? "shared link" : "shared file",
    ),
    before: value.before as string | undefined,
  };
}

const isMention: Check<Mention> = (value): value is Mention =>
  record(value) &&
  isMessage(value.message) &&
  textOrNull(value.server_id) &&
  textOrNull(value.server_name) &&
  textOrNull(value.channel_name) &&
  absentOr(value.channel_starter_key, textOrNull) &&
  absentOr(value.forum_name, textOrNull) &&
  absentOr(value.forum_id, textOrNull) &&
  (value.channel_kind === "text" ||
    value.channel_kind === "voice" ||
    value.channel_kind === "post" ||
    value.channel_kind === "dm" ||
    value.channel_kind === "group");

/** A page of mentions with its whole rows. The next page starts below the
 *  oldest row the server sent, also when that row was left out. */
export function wholeMentionPage(value: unknown): MentionPage {
  if (!record(value) || !flag(value.has_more))
    throw malformed("mention page", value);
  const mentions = wholeRows(value.mentions, isMention, "mention");
  const oldest: unknown = (value.mentions as unknown[]).at(-1);
  const order =
    record(oldest) && record(oldest.message)
      ? oldest.message.created_order
      : undefined;
  return {
    mentions,
    next: value.has_more && count(order) ? order : null,
  };
}

/** The rows of a list that are whole; the others are reported and left out.
 *  Something that is no list at all fails the request. */
export function wholeRows<T>(
  value: unknown,
  check: Check<T>,
  what: string,
): T[] {
  if (!Array.isArray(value)) throw malformed(`${what} list`, value);
  return value.filter((row): row is T => {
    if (check(row)) return true;
    reportMalformed(what, row);
    return false;
  });
}

/** A single object, whole, or the request fails. */
export function whole<T>(value: unknown, check: Check<T>, what: string): T {
  if (check(value)) return value;
  throw malformed(what, value);
}

/** The error of a request whose answer is not what the server sends; says
 *  so once in the console. */
export function malformed(what: string, value: unknown): ApiError {
  reportMalformed(what, value);
  return new ApiError(
    "malformed_answer",
    0,
    `The server sent a malformed ${what}.`,
  );
}

/** A request whose answer was rejected: it may still have done its work. */
export function isMalformedAnswer(error: unknown): boolean {
  return error instanceof ApiError && error.code === "malformed_answer";
}
