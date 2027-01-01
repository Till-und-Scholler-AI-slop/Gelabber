// One function per API route. No caching here; `queries.ts` owns that.

import { api } from "../api/client.ts";
import {
  isChannel,
  isMemberJoin,
  isNamedMembers,
  isOwnTemplate,
  isRules,
  isServer,
  isServerDetail,
  isServerStats,
  isStarterLayout,
  isTemplateLink,
  isTemplatePreview,
  whole,
  wholeAuditPage,
  wholeRows,
} from "../api/wire.ts";
import { withStarterName, withStarterNames } from "./starterNames.ts";
import type { RequestState } from "../discover/types.ts";
import type { ChannelPlace } from "./channelMoves.ts";
import type { RailLayout } from "./railLayout.ts";
import type {
  AccountAgeDays,
  ServerProfile,
  AuditFilter,
  AuditPage,
  Ban,
  Category,
  Channel,
  ContentWarning,
  CreateCategoryInput,
  CreateChannelInput,
  CreateInviteInput,
  CreateRoleInput,
  Invite,
  InvitePreview,
  PublicInvitePreview,
  JoinsPause,
  MemberRoles,
  OwnTemplate,
  RoleMembers,
  RoleMembersChange,
  Server,
  ServerDetail,
  ServerRole,
  ServerEmoji,
  Bot,
  ServerSafety,
  ServerSafetyInput,
  ServerStats,
  TemplateLink,
  UpdateCategoryInput,
  UpdateChannelInput,
  UpdateRoleInput,
  UpdateServerInput,
  WaitMinutes,
  NewWebhook,
  Webhook,
} from "./types.ts";

/** A server row the server answered with, whole, or the request fails. */
export const wholeServer = (value: unknown): Server =>
  whole(value, isServer, "server");
const wholeDetail = (value: unknown): ServerDetail =>
  withStarterNames(whole(value, isServerDetail, "server detail"));
const wholeChannel = (value: unknown): Channel =>
  withStarterName(whole(value, isChannel, "channel"));

export const listServers = (signal?: AbortSignal) =>
  api<unknown>("/servers", { signal }).then((rows) =>
    wholeRows(rows, isServer, "server"),
  );

export const getServer = (
  id: string,
  signal?: AbortSignal,
  timeoutMs?: number,
) => api<unknown>(`/servers/${id}`, { signal, timeoutMs }).then(wholeDetail);

/** The same, but a very large server lists only the members the channel
 * names, marked `members_left_out`. A server before v0.34 lists all. */
export const getServerFor = (
  id: string,
  channelId: string,
  signal?: AbortSignal,
) =>
  api<unknown>(`/servers/${id}?people_of=${channelId}`, { signal }).then(
    wholeDetail,
  );

/** Everyone of the server whose name one of `texts` starts with, and how many
 * members it has. */
export const namedMembers = (
  id: string,
  texts: readonly string[],
  signal?: AbortSignal,
) =>
  api<unknown>(`/servers/${id}/members/named`, {
    method: "POST",
    body: { texts },
    signal,
  }).then((value) => whole(value, isNamedMembers, "named members"));

/** `template` is a starter layout's id or a template link's code. */
export const createServer = (name: string, template: string) =>
  api<unknown>("/servers", { method: "POST", body: { name, template } }).then(
    wholeDetail,
  );

/** The layouts a new server can start with, the empty one first. */
export const listStarterLayouts = (signal?: AbortSignal) =>
  api<unknown>("/templates", { signal }).then((rows) =>
    wholeRows(rows, isStarterLayout, "starter layout"),
  );

/** What a template link holds (GEL-142). */
export const previewTemplate = (code: string, signal?: AbortSignal) =>
  api<unknown>(`/templates/${encodeURIComponent(code)}`, { signal }).then(
    (value) => whole(value, isTemplatePreview, "template"),
  );

const wholeTemplateLink = (value: unknown): TemplateLink =>
  whole(value, isTemplateLink, "template link");

/** The owner's view of the server's template link; these four are theirs. */
export const getTemplate = (
  serverId: string,
  signal?: AbortSignal,
): Promise<OwnTemplate> =>
  api<unknown>(`/servers/${serverId}/template`, { signal }).then((value) =>
    whole(value, isOwnTemplate, "server template"),
  );

export const createTemplate = (serverId: string) =>
  api<unknown>(`/servers/${serverId}/template`, { method: "POST" }).then(
    wholeTemplateLink,
  );

export const syncTemplate = (serverId: string) =>
  api<unknown>(`/servers/${serverId}/template`, { method: "PUT" }).then(
    wholeTemplateLink,
  );

export const deleteTemplate = (serverId: string) =>
  api<null>(`/servers/${serverId}/template`, { method: "DELETE" });

export const updateServer = (id: string, patch: UpdateServerInput) =>
  api<unknown>(`/servers/${id}`, { method: "PATCH", body: patch }).then(
    wholeServer,
  );

/** A square image rendered at `SERVER_ICON_TARGET`; needs `manage_server`. */
export const uploadServerIcon = (id: string, image: Blob) =>
  api<unknown>(`/servers/${id}/icon`, { method: "PUT", body: image }).then(
    wholeServer,
  );

export const removeServerIcon = (id: string) =>
  api<unknown>(`/servers/${id}/icon`, { method: "DELETE" }).then(wholeServer);

/** An image rendered at `BANNER_TARGET`; needs `manage_server`. */
export const uploadServerBanner = (id: string, image: Blob) =>
  api<unknown>(`/servers/${id}/banner`, { method: "PUT", body: image }).then(
    wholeServer,
  );

export const removeServerBanner = (id: string) =>
  api<unknown>(`/servers/${id}/banner`, { method: "DELETE" }).then(wholeServer);

/** `image` as `prepareEmoji` made it; these three need `manage_server`. */
export const addServerEmoji = (id: string, name: string, image: Blob) =>
  api<ServerEmoji>(`/servers/${id}/emoji?name=${encodeURIComponent(name)}`, {
    method: "POST",
    body: image,
  });

export const renameServerEmoji = (id: string, emojiId: string, name: string) =>
  api<ServerEmoji>(`/servers/${id}/emoji/${emojiId}`, {
    method: "PATCH",
    body: { name },
  });

export const deleteServerEmoji = (id: string, emojiId: string) =>
  api<null>(`/servers/${id}/emoji/${emojiId}`, { method: "DELETE" });

/** The bots of a server (GEL-292); all of these need `manage_server`. */
export const listBots = (serverId: string, signal?: AbortSignal) =>
  api<Bot[]>(`/servers/${serverId}/bots`, { signal });

/** The answer alone carries the token. */
export const createBot = (serverId: string, name: string) =>
  api<Bot & { token: string }>(`/servers/${serverId}/bots`, {
    method: "POST",
    body: { name },
  });

export const renameBot = (serverId: string, botId: string, name: string) =>
  api<Bot>(`/servers/${serverId}/bots/${botId}`, {
    method: "PATCH",
    body: { name },
  });

/** Ends the bot's token and answers its new one. */
export const newBotToken = (serverId: string, botId: string) =>
  api<{ token: string }>(`/servers/${serverId}/bots/${botId}/token`, {
    method: "POST",
  });

/** An image rendered at `AVATAR_TARGET`; `null` removes the picture. */
export const setBotPicture = (
  serverId: string,
  botId: string,
  image: Blob | null,
) =>
  api<Bot>(`/servers/${serverId}/bots/${botId}/avatar`, {
    ...(image ? { method: "PUT", body: image } : { method: "DELETE" }),
  });

export const deleteBot = (serverId: string, botId: string) =>
  api<null>(`/servers/${serverId}/bots/${botId}`, { method: "DELETE" });

/** The webhooks of the server's text channels the caller sees (GEL-337); all
 * of these need `manage_server`. */
export const listWebhooks = (serverId: string, signal?: AbortSignal) =>
  api<Webhook[]>(`/servers/${serverId}/webhooks`, { signal });

const webhookPath = ({ id, channel_id }: Pick<Webhook, "id" | "channel_id">) =>
  `/channels/${channel_id}/webhooks/${id}`;

/** The answer alone carries the token. */
export const createWebhook = (channelId: string, name: string) =>
  api<NewWebhook>(`/channels/${channelId}/webhooks`, {
    method: "POST",
    body: { name },
  });

export const updateWebhook = (
  webhook: Webhook,
  patch: { name?: string; allow_mentions?: boolean },
) => api<Webhook>(webhookPath(webhook), { method: "PATCH", body: patch });

/** Ends the webhook's address and answers its new one. */
export const newWebhookToken = (webhook: Webhook) =>
  api<NewWebhook>(`${webhookPath(webhook)}/token`, { method: "POST" });

/** An image rendered at `AVATAR_TARGET`; `null` removes the picture. */
export const setWebhookPicture = (webhook: Webhook, image: Blob | null) =>
  api<Webhook>(`${webhookPath(webhook)}/avatar`, {
    ...(image ? { method: "PUT", body: image } : { method: "DELETE" }),
  });

export const deleteWebhook = (webhook: Webhook) =>
  api<null>(webhookPath(webhook), { method: "DELETE" });

/** Where another service posts to. */
export const webhookUrl = ({ id, token }: NewWebhook): string =>
  `${window.location.origin}/api/webhooks/${id}/${token}`;

export const deleteServer = (id: string) =>
  api<null>(`/servers/${id}`, { method: "DELETE" });

export const leaveServer = (id: string) =>
  api<null>(`/servers/${id}/leave`, { method: "POST" });

export const createCategory = (serverId: string, input: CreateCategoryInput) =>
  api<Category>(`/servers/${serverId}/categories`, {
    method: "POST",
    body: input,
  });

export const updateCategory = (id: string, patch: UpdateCategoryInput) =>
  api<Category>(`/categories/${id}`, { method: "PATCH", body: patch }).then(
    withStarterName,
  );

/** Gives the listed channels of the category its two role lists (GEL-95). */
export const applyCategoryAccess = (id: string, channelIds: string[]) =>
  api<null>(`/categories/${id}/apply-access`, {
    method: "POST",
    body: { channel_ids: channelIds },
  });

export const deleteCategory = (id: string) =>
  api<null>(`/categories/${id}`, { method: "DELETE" });

/** Who sees, writes in or speaks in a channel: the fields given. */
function accessFields(
  input: Pick<
    UpdateChannelInput,
    "limited" | "role_ids" | "member_ids" | "send_limited" | "send_role_ids"
  >,
) {
  return Object.fromEntries(
    (
      [
        "limited",
        "role_ids",
        "member_ids",
        "send_limited",
        "send_role_ids",
      ] as const
    ).flatMap((key) => (input[key] !== undefined ? [[key, input[key]]] : [])),
  );
}

/** Puts the channel into the category, or none, after another one there or
 * first (GEL-174). */
export const moveChannel = (id: string, to: ChannelPlace) =>
  api<null>(`/channels/${id}/position`, {
    method: "PUT",
    body: { category_id: to.category, after: to.after },
  });

/** Puts the category after another one, or first (GEL-174). */
export const moveCategory = (id: string, after: string | null) =>
  api<null>(`/categories/${id}/position`, { method: "PUT", body: { after } });

export const createChannel = (serverId: string, input: CreateChannelInput) =>
  api<unknown>(`/servers/${serverId}/channels`, {
    method: "POST",
    body: {
      name: input.name,
      kind: input.kind,
      category_id: input.category_id ?? "",
      ...(input.topic ? { topic: input.topic } : {}),
      ...(input.content_warning
        ? { content_warning: input.content_warning }
        : {}),
      ...accessFields(input),
    },
  }).then(wholeChannel);

export const updateChannel = (id: string, patch: UpdateChannelInput) =>
  api<unknown>(`/channels/${id}`, {
    method: "PATCH",
    body: {
      ...(patch.name !== undefined ? { name: patch.name } : {}),
      ...(patch.starter_key !== undefined
        ? { starter_key: patch.starter_key }
        : {}),
      ...(patch.category_id !== undefined
        ? { category_id: patch.category_id ?? "" }
        : {}),
      ...(patch.user_limit !== undefined
        ? { user_limit: patch.user_limit ?? 0 }
        : {}),
      ...(patch.audio_quality !== undefined
        ? { audio_quality: patch.audio_quality }
        : {}),
      ...(patch.topic !== undefined ? { topic: patch.topic } : {}),
      ...(patch.content_warning !== undefined
        ? { content_warning: patch.content_warning }
        : {}),
      ...(patch.require_tag !== undefined
        ? { require_tag: patch.require_tag }
        : {}),
      ...accessFields(patch),
    },
  }).then(wholeChannel);

export const deleteChannel = (id: string) =>
  api<null>(`/channels/${id}`, { method: "DELETE" });

export const listInvites = (serverId: string, signal?: AbortSignal) =>
  api<Invite[]>(`/servers/${serverId}/invites`, { signal });

/** The caller's own links that still work, newest first; any member. */
export const listOwnInvites = (serverId: string, signal?: AbortSignal) =>
  api<Invite[]>(`/servers/${serverId}/invites/mine`, { signal });

export const createInvite = (serverId: string, input: CreateInviteInput) =>
  api<Invite>(`/servers/${serverId}/invites`, { method: "POST", body: input });

export const revokeInvite = (code: string) =>
  api<null>(`/invites/${code}`, { method: "DELETE" });

export const previewInvite = (code: string, signal?: AbortSignal) =>
  api<InvitePreview>(`/invites/${encodeURIComponent(code)}`, { signal });

/** The preview for someone without a session (GEL-123). */
export const previewPublicInvite = (code: string, signal?: AbortSignal) =>
  api<PublicInvitePreview>(`/invites/${encodeURIComponent(code)}/public`, {
    signal,
  });

/** Asks to join through a link that leads to a request (GEL-153). */
export const requestInvite = (code: string, message: string) =>
  api<{ request: RequestState }>(
    `/invites/${encodeURIComponent(code)}/request`,
    { method: "POST", body: { message } },
  );

export const joinInvite = (code: string) =>
  api<unknown>(`/invites/${encodeURIComponent(code)}/join`, {
    method: "POST",
  }).then(wholeServer);

/** Who leaves the server, and why if the moderator said so. */
export type Removal = { memberId: string; reason?: string };

/** A blank reason is left out: the API stores none. */
const removalBody = ({ memberId, reason }: Removal) => {
  const why = reason?.trim();
  return why ? { user_id: memberId, reason: why } : { user_id: memberId };
};

export const kickMember = (serverId: string, removal: Removal) =>
  api<null>(`/servers/${serverId}/kick`, {
    method: "POST",
    body: removalBody(removal),
  });

/** How far back a ban deletes the member's messages in the server, in
 * seconds: none, the last hour, day or week (GEL-118). */
export const DELETE_MESSAGES_SECONDS = [0, 3600, 86400, 604800] as const;
export type DeleteMessagesSeconds = (typeof DELETE_MESSAGES_SECONDS)[number];

export type BanInput = Removal & {
  deleteMessagesSeconds: DeleteMessagesSeconds;
};

export const banMember = (
  serverId: string,
  { deleteMessagesSeconds, ...removal }: BanInput,
) =>
  api<null>(`/servers/${serverId}/ban`, {
    method: "POST",
    body: {
      ...removalBody(removal),
      delete_messages_seconds: deleteMessagesSeconds,
    },
  });

/** The lengths a timeout may have, in seconds (GEL-113): 60 seconds,
 * 5 and 10 minutes, an hour, a day, a week. */
export const TIMEOUT_SECONDS = [60, 300, 600, 3600, 86400, 604800] as const;
export type TimeoutSeconds = (typeof TIMEOUT_SECONDS)[number];

/** Who gets a timeout, for how long, and why if the moderator said so. */
export type Timeout = Removal & { seconds: TimeoutSeconds };

/** Sets or replaces the member's timeout; answers its end. */
export const timeoutMember = (
  serverId: string,
  { memberId, seconds, reason }: Timeout,
) => {
  const why = reason?.trim();
  return api<{ timeout_until: string }>(
    `/servers/${serverId}/members/${memberId}/timeout`,
    { method: "PUT", body: why ? { seconds, reason: why } : { seconds } },
  );
};

/** Ends the member's timeout now; also fine when none runs. */
export const liftTimeout = (serverId: string, memberId: string) =>
  api<null>(`/servers/${serverId}/members/${memberId}/timeout`, {
    method: "DELETE",
  });

/** The texts of the caller's server profile; a field left out stays. */
export type ServerProfileTexts = Partial<
  Record<"nickname" | "bio" | "pronouns", string>
>;

/** Sets texts of the caller's profile in the server (GEL-91, GEL-94),
 * trimmed; empty shows the account's again. Answers the profile saved. */
export const setServerProfileTexts = (
  serverId: string,
  texts: ServerProfileTexts,
) =>
  api<ServerProfile>(`/servers/${serverId}/members/me`, {
    method: "PATCH",
    body: Object.fromEntries(
      Object.entries(texts).map(([field, text]) => [
        field,
        text.trim() || null,
      ]),
    ),
  });

/** Uploads a picture of the caller's profile in the server (GEL-94), or
 * with `null` shows the account's again. Answers the profile saved. */
export const setServerPicture = (
  serverId: string,
  part: "avatar" | "banner",
  image: Blob | null,
) =>
  api<ServerProfile>(
    `/servers/${serverId}/members/me/${part}`,
    image ? { method: "PUT", body: image } : { method: "DELETE" },
  );

/** A moderator clears someone else's nickname in the server (GEL-91). */
export const resetNickname = (serverId: string, memberId: string) =>
  api<null>(`/servers/${serverId}/members/${memberId}/nickname`, {
    method: "DELETE",
  });

/** Several members at once (GEL-121), up to 50; the reason as for one. */
export type BulkRemoval = { userIds: string[]; reason?: string };
export type BulkBanInput = BulkRemoval & {
  deleteMessagesSeconds: DeleteMessagesSeconds;
};

const bulkBody = ({ userIds, reason }: BulkRemoval) => {
  const why = reason?.trim();
  return why ? { user_ids: userIds, reason: why } : { user_ids: userIds };
};

/** Who was banned, and whom the server refused (owner, self, not ranked
 * below the caller, no such account); both sorted. */
export type BulkBanResult = { banned: string[]; refused: string[] };
export type BulkKickResult = { kicked: string[]; refused: string[] };

export const banMembers = (
  serverId: string,
  { deleteMessagesSeconds, ...removal }: BulkBanInput,
) =>
  api<BulkBanResult>(`/servers/${serverId}/bans`, {
    method: "POST",
    body: {
      ...bulkBody(removal),
      delete_messages_seconds: deleteMessagesSeconds,
    },
  });

export const kickMembers = (serverId: string, removal: BulkRemoval) =>
  api<BulkKickResult>(`/servers/${serverId}/kicks`, {
    method: "POST",
    body: bulkBody(removal),
  });

/** What a moderator set for a member's voice in the server (GEL-145). */
export type VoiceMutes = { muted: boolean; deafened: boolean };

/** Voice moderation (GEL-145) needs `moderate_members` and a rank above
 * the member's. Takes the member's seat in the server's voice. */
export const disconnectVoice = (serverId: string, userId: string) =>
  api<null>(`/servers/${serverId}/voice/disconnect`, {
    method: "POST",
    body: { user_id: userId },
  });

/** Moves the member's seat to `channelId`, a voice channel of the server. */
export const moveVoice = (
  serverId: string,
  userId: string,
  channelId: string,
) =>
  api<null>(`/servers/${serverId}/voice/move`, {
    method: "POST",
    body: { user_id: userId, channel_id: channelId },
  });

/** Mutes or deafens the member for everyone, or lifts it; answers what
 * holds now. */
export const muteVoice = (
  serverId: string,
  userId: string,
  change: Partial<VoiceMutes>,
) =>
  api<VoiceMutes>(`/servers/${serverId}/voice/mute`, {
    method: "POST",
    body: { user_id: userId, ...change },
  });

/** The voice channels the member may be moved to, the current one too. */
export const voiceDestinations = (
  serverId: string,
  userId: string,
  signal?: AbortSignal,
) =>
  api<{ channel_ids: string[] }>(
    `/servers/${serverId}/voice/destinations?user_id=${encodeURIComponent(userId)}`,
    { signal },
  );

/** Whom the caller may ring into the voice channel they sit in (GEL-202),
 * with the seconds until the next ring of those they rang. */
export const ringCandidates = (channelId: string, signal?: AbortSignal) =>
  api<{ members: { user_id: string; retry_after?: number }[] }>(
    `/channels/${channelId}/ring`,
    { signal },
  );

export const ringMember = (channelId: string, userId: string) =>
  api<null>(`/channels/${channelId}/ring`, {
    method: "POST",
    body: { user_id: userId },
  });

/** Answers a ring into the channel on all of the account's devices. Whether
 * one was open; without an answer from the server it counts as none. */
export const answerRing = (channelId: string): Promise<boolean> =>
  api<null>(`/channels/${channelId}/ring`, { method: "DELETE" }).then(
    () => true,
    () => false,
  );

/** The inactivity choices of "Remove inactive members" (GEL-126). */
export const PRUNE_DAYS = [7, 30, 90] as const;
export type PruneDays = (typeof PRUNE_DAYS)[number];
/** Members inactive for `days`; holders of a custom role only with `roles`. */
export type PruneInput = { days: PruneDays; roles: boolean };

/** How many members `pruneMembers` would remove now. */
export const countPrunable = (
  serverId: string,
  { days, roles }: PruneInput,
  signal?: AbortSignal,
) =>
  api<{ count: number }>(
    `/servers/${serverId}/prune?days=${days}&roles=${roles}`,
    { signal },
  );

/** Removes them; a prune is a kick, so they may rejoin by invite. */
export const pruneMembers = (serverId: string, input: PruneInput) =>
  api<{ count: number }>(`/servers/${serverId}/prune`, {
    method: "POST",
    body: input,
  });

/** Needs `manage_server` or `moderate_members`; fifty entries a page. */
export function auditPath(
  serverId: string,
  filter: AuditFilter,
  before: number | undefined,
): string {
  const search = new URLSearchParams();
  if (filter.actor) search.set("actor", filter.actor);
  if (filter.kind) search.set("kind", filter.kind);
  if (before !== undefined) search.set("before", String(before));
  const query = search.toString();
  return `/servers/${serverId}/audit${query ? `?${query}` : ""}`;
}

export const listAudit = (
  serverId: string,
  filter: AuditFilter,
  before: number | undefined,
  signal?: AbortSignal,
): Promise<AuditPage> =>
  api<unknown>(auditPath(serverId, filter, before), { signal }).then(
    wholeAuditPage,
  );

export const listBans = (serverId: string, signal?: AbortSignal) =>
  api<Ban[]>(`/servers/${serverId}/bans`, { signal });

/** How each member joined, for moderators (GEL-166); a member left out
 * joined before v0.20. */
export const listMemberJoins = (serverId: string, signal?: AbortSignal) =>
  api<unknown>(`/servers/${serverId}/members/joins`, { signal }).then((rows) =>
    wholeRows(rows, isMemberJoin, "member join"),
  );

export const unbanMember = (serverId: string, userId: string) =>
  api<null>(`/servers/${serverId}/bans/${userId}`, { method: "DELETE" });

/** Needs `manage_server` or `moderate_members`. */
export const getSafety = (serverId: string, signal?: AbortSignal) =>
  api<ServerSafety>(`/servers/${serverId}/safety`, { signal });

/** Needs `manage_server`. */
export const putSafety = (serverId: string, input: ServerSafetyInput) =>
  api<ServerSafety>(`/servers/${serverId}/safety`, {
    method: "PUT",
    body: input,
  });

/** Needs `manage_server` (GEL-288). */
export const getStats = (
  serverId: string,
  signal?: AbortSignal,
): Promise<ServerStats> =>
  api<unknown>(`/servers/${serverId}/stats`, { signal }).then((value) =>
    whole(value, isServerStats, "server statistics"),
  );

/** The choices of "Zeit bis AFK" (GEL-198), in seconds. */
export const AFK_TIMES = [300, 900, 1800, 3600] as const;

/** The choices of Sicherheit's waiting period and account age (GEL-157). */
export const WAIT_MINUTES = [
  5, 10, 60, 1440,
] as const satisfies readonly WaitMinutes[];
export const ACCOUNT_AGE_DAYS = [
  1, 7,
] as const satisfies readonly AccountAgeDays[];

/** How long a pause of joins lasts, in hours (GEL-157); `null` until a
 * moderator resumes joins. */
export const PAUSE_HOURS = [1, 6, 24, null] as const;
export type PauseHours = (typeof PAUSE_HOURS)[number];
export type PauseInput = { hours: PauseHours; dms: boolean };

/** Needs `manage_server` or `moderate_members`; replaces a running pause
 * and answers the new one. */
export const pauseJoins = (serverId: string, input: PauseInput) =>
  api<JoinsPause>(`/servers/${serverId}/joins-pause`, {
    method: "PUT",
    body: input,
  });

/** Needs `manage_server` or `moderate_members`; also fine when no pause
 * runs. */
export const resumeJoins = (serverId: string) =>
  api<null>(`/servers/${serverId}/joins-pause`, { method: "DELETE" });

/** Needs `manage_server`; the role lands after the others. */
export const createRole = (serverId: string, input: CreateRoleInput) =>
  api<ServerRole>(`/servers/${serverId}/roles`, {
    method: "POST",
    body: input,
  });

/** Needs `manage_server`; the copy ranks right below the role, with its
 * colour, flags and channels but no holders (GEL-323). */
export const duplicateRole = (id: string, name: string) =>
  api<ServerRole>(`/roles/${id}/duplicate`, {
    method: "POST",
    body: { name },
  });

export const updateRole = (id: string, patch: UpdateRoleInput) =>
  api<ServerRole>(`/roles/${id}`, { method: "PATCH", body: patch });

export const deleteRole = (id: string) =>
  api<null>(`/roles/${id}`, { method: "DELETE" });

/** The account's servers and folders on its rail, top to bottom (GEL-192). */
export const putRail = (items: RailLayout) =>
  api<null>("/users/me/rail", { method: "PUT", body: { items } });

/** Every custom role id once, highest first; the answer is the roles in
 * their new order (GEL-317). */
export const reorderRoles = (serverId: string, roleIds: string[]) =>
  api<ServerRole[]>(`/servers/${serverId}/roles/order`, {
    method: "PUT",
    body: { role_ids: roleIds },
  });

/** Full replacement of a member's custom roles. */
export const setMemberRoles = (
  serverId: string,
  userId: string,
  roleIds: string[],
) =>
  api<MemberRoles>(`/servers/${serverId}/members/${userId}/roles`, {
    method: "PUT",
    body: { role_ids: roleIds },
  });

/** Gives the role to `add` and takes it from `remove` (GEL-88); the answer
 * is every holder after the change. */
export const setRoleMembers = ({ roleId, add, remove }: RoleMembersChange) =>
  api<RoleMembers>(`/roles/${roleId}/members`, {
    method: "POST",
    body: { add, remove },
  });

/** Takes (`chosen`) or drops a role members choose themselves (GEL-163);
 * the answer is the caller's roles after it. */
export const chooseRole = (serverId: string, roleId: string, chosen: boolean) =>
  api<MemberRoles>(`/servers/${serverId}/members/me/roles/${roleId}`, {
    method: chosen ? "PUT" : "DELETE",
  });

/** "Rollen wählen" after joining is done or skipped, on every device
 * (GEL-163). */
export const closeRoleChoice = (serverId: string) =>
  api<null>(`/servers/${serverId}/members/me/role-choice`, {
    method: "DELETE",
  });

/** The caller accepts the rules of `version`, the one they read
 * (GEL-160). */
export const acceptRules = (serverId: string, version: number) =>
  api<null>(`/servers/${serverId}/rules/accept`, {
    method: "POST",
    body: { version },
  });

/** The caller wants to see the channel despite the warning they read
 * (GEL-264). */
export const acknowledgeChannel = (
  channelId: string,
  content_warning: ContentWarning,
) =>
  api<null>(`/channels/${channelId}/acknowledge`, {
    method: "POST",
    body: { content_warning },
  });

/** The caller says that they are old enough for the 18+ server (GEL-264). */
export const acknowledgeServer = (serverId: string) =>
  api<null>(`/servers/${serverId}/acknowledge`, { method: "POST" });

/** Every member but the owner has to accept the rules again (GEL-160). */
export const askRulesAgain = (serverId: string) =>
  api<unknown>(`/servers/${serverId}/rules/ask-again`, {
    method: "POST",
  }).then((value) => whole(value, isRules, "rules"));

/** The owner hands the server to another member (#519); the answer is the
 * server as the caller now sees it, as a member. */
export const transferServer = (serverId: string, userId: string) =>
  api<unknown>(`/servers/${serverId}/transfer`, {
    method: "POST",
    body: { user_id: userId },
  }).then(wholeServer);

/** The link people paste: same origin, web route `/invite/{code}`. */
export function inviteUrl(code: string): string {
  return `${window.location.origin}/invite/${code}`;
}

export function templateUrl(code: string): string {
  return `${window.location.origin}/template/${code}`;
}
