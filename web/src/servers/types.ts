// Wire shapes of `/api/servers/*` (see `backend/api/src/servers`).

import type { ProfileCard } from "../auth/types.ts";
import type { Measure } from "../components/measure.ts";
import type { JoinMode, Listing } from "../discover/types.ts";
import type { ForumTag } from "../forums/types.ts";

export type Permission =
  | "administrator"
  | "manage_server"
  | "manage_channels"
  | "manage_messages"
  | "pin_messages"
  | "send_messages"
  | "send_files"
  | "join_voice"
  | "go_live"
  | "mention_everyone"
  | "moderate_members"
  | "create_invites"
  | "add_reactions"
  | "embed_links"
  | "read_history"
  | "speak"
  | "camera"
  | "voice_activity"
  | "view_channels";

export type Role = "owner" | "member";

export type ChannelKind = "text" | "voice" | "forum" | "media";

/** What a channel warns of before someone opens it for the first time
 * (GEL-264). */
export type ContentWarning = "spoiler" | "adult";

/** The microphone bitrate people in a voice channel send with (GEL-158). */
export type ChannelAudioQuality = "standard" | "high" | "music";

/** A server as the signed-in user sees it: the sidebar list item. */
export type Server = {
  id: string;
  name: string;
  owner_id: string;
  /** Uploaded icon (`/api/server-icons/…`); without one the initials show.
   * Optional: lists cached before the field existed lack it. */
  icon_url?: string | null;
  /** Uploaded banner (`/api/server-banners/…`), 3:1, behind the name above
   * the channels (GEL-130). */
  banner_url: string | null;
  /** One line about the server, empty without one; the directory shows the
   * same. */
  description: string;
  created_at: string;
  role: Role;
  /** The caller's effective flags (everything for the owner). */
  permissions: Permission[];
  /** The mask every non-owner member holds. */
  member_permissions: Permission[];
  /** An operator blocked the server: it stays listed, but everything else
   * answers `403 server_blocked`. */
  blocked: boolean;
  /** The end of the caller's own timeout here (GEL-113): until then they
   * do not write, react or join voice, while `permissions` still lists
   * what their roles grant. An end that has passed means nothing
   * (`activeHold`). */
  timeout_until: string | null;
  /** The block's reason, end and contact while `blocked` (GEL-176).
   * Optional: lists cached before the field existed lack it. */
  block?: Measure | null;
  /** The end of the caller's waiting period as a new member (GEL-157):
   * until then, as with a timeout, they do not write, react or join voice.
   * `null` when they do not wait (`activeHold`). */
  waiting_until: string | null;
  /** The running pause of joins (GEL-157), sent only to holders of
   * `manage_server` or `moderate_members`; `null` for everyone else and
   * when none runs. A pause whose `until` has passed means nothing
   * (`activeJoinsPause`). */
  joins_pause: JoinsPause | null;
  /** What members without their own setting for this server get (GEL-203):
   * push, badges and pop-ups follow it. */
  default_notify_level: ServerNotifyLevel;
  /** The voice channel idle members are moved to, where nobody speaks
   * (GEL-198), also for who cannot see it; null for none. */
  afk_channel_id: string | null;
  /** After how many seconds without input or speech (`AFK_TIMES`). */
  afk_timeout_s: number;
  /** The text channel where a line says who joined (GEL-138), also for who
   * cannot see it; null for none. */
  system_channel_id: string | null;
  /** The caller joined and has not closed "Rollen wählen" yet (GEL-163). */
  role_choice: boolean;
  /** New members need approval (GEL-153), except through a link that admits
   * directly. */
  join_approval: boolean;
  /** What a request to join is asked (GEL-150), `null` for nothing, and
   * whether it needs a message. */
  join_request_prompt: string | null;
  join_message_required: boolean;
  /** The caller has to accept `ServerDetail.rules` before they write, react
   * or join voice (GEL-160). */
  needs_rules: boolean;
  /** The folder the account keeps the server in on its rail (GEL-192),
   * `null` in none; the list comes in the rail's order. Absent from a v0.30
   * server, which takes no arrangement from here (remove in v0.32). */
  rail_folder?: RailFolder | null;
  /** Since when the statistics count (GEL-288). Absent from a v0.31 server,
   * which has none (remove in v0.33). */
  stats_since?: string;
  /** An 18+ server (GEL-264): each member confirms once that they are 18 or
   * older, and strangers never find it in the directory. Absent from a v0.31
   * server, which knows no content warnings (remove in v0.33). */
  adult?: boolean;
  /** The caller has not confirmed that yet. Absent likewise (remove in
   * v0.33). */
  adult_notice?: boolean;
  /** The accent colour the server suggests (GEL-232), `#rrggbb`, `null` for
   * none. Absent from a v0.31 server, which takes none (remove in v0.33). */
  accent?: string | null;
  /** The server has a whiteboard (GEL-284). Absent from a v0.31 server, which
   * has none (remove in v0.33). */
  whiteboard?: boolean;
};

/** A folder of servers on the account's rail. */
export type RailFolder = {
  id: string;
  /** `null`: called after its servers. */
  name: string | null;
  /** A `PaletteColor`, or one a newer server knows. */
  color: string | null;
};

/** The levels a server's default can take (GEL-203). */
export type ServerNotifyLevel = "all" | "mentions";

/** A pause of every way into a server (GEL-157): invites, the directory
 * and join requests, and with `dms` new direct messages between its
 * members who are not friends. `until: null` lasts until a moderator
 * resumes joins. */
export type JoinsPause = { until: string | null; dms: boolean };

/** A category carries a channel's two role lists (GEL-95): new channels in
 * it start with them, and "Auch auf … übertragen" sets them on its
 * channels. */
export type Category = {
  id: string;
  server_id: string;
  name: string;
  /** Which category of a new server this is, until it is renamed
   * (GEL-115); `name` is then in the interface's language
   * (starterNames.ts). */
  starter_key?: string | null;
  created_at: string;
  /** Who sees new channels, as `Channel.limited`. */
  limited: boolean;
  role_ids: string[];
  /** Who writes or speaks in new channels, as `Channel.send_limited`. */
  send_limited: boolean;
  send_role_ids: string[];
};

export type Channel = {
  id: string;
  server_id: string;
  category_id: string | null;
  name: string;
  /** Which channel of a new server this is, as `Category.starter_key`. */
  starter_key?: string | null;
  kind: ChannelKind;
  created_at: string;
  /** Seen only by the owner, administrators, holders of one of `role_ids`
   * and the `member_ids`. Limited with neither: "Nur Inhaber". */
  limited: boolean;
  /** The roles a limited channel is for; empty when it is not limited. */
  role_ids: string[];
  /** The single members a limited channel is opened to (GEL-99), by user
   * id; empty when it is not limited. Absent from a server before v0.19. */
  member_ids?: string[];
  /** Who writes in a text channel, who speaks in a voice channel (GEL-92):
   * only the owner, administrators and holders of one of `send_role_ids`.
   * A list whose last role was deleted leaves the owner and administrators.
   * Absent from a server before v0.19: everyone who sees the channel. */
  send_limited?: boolean;
  /** The roles of a `send_limited` channel; empty when it is not. */
  send_role_ids?: string[];
  /** How many people may be in a voice channel at once (GEL-158); `null`
   * for no limit and in a text channel. */
  user_limit: number | null;
  /** "standard" in a text channel. */
  audio_quality: ChannelAudioQuality;
  /** What the channel is for (GEL-186), in a message's wire form; `null` for
   * none. Absent from a v0.30 server, which knows none (remove in v0.32). */
  topic?: string | null;
  /** `null` for none. Absent from a v0.31 server, which knows none (remove
   * in v0.33). */
  content_warning?: ContentWarning | null;
  /** A forum's tags, in order (GEL-272); only a forum has them. */
  tags?: ForumTag[];
  /** New posts of the forum need a tag; absent: they do not. */
  require_tag?: true;
};

export type Member = Pick<
  ProfileCard,
  | "status_text"
  | "status_emoji"
  | "accent_color"
  | "avatar_decoration"
  | "name_font"
  | "name_color"
  | "tag"
> & {
  user_id: string;
  name: string;
  username: string;
  avatar_url: string | null;
  joined_at: string;
  role: Role;
  /** The member's custom roles, by position. */
  role_ids: string[];
  /** The end of the member's timeout (GEL-113), as on `Server`: sent to
   * moderators for everyone, to anyone else only on their own row. */
  timeout_until?: string | null;
  /** The member deactivated their account (GEL-287). */
  deactivated: boolean;
  /** A bot of this server (GEL-292). Absent from a v0.31 server, which has
   * none (remove in v0.33). */
  bot?: boolean;
  /** The name the member gave themselves in this server (GEL-91); null
   * for none. */
  nickname: string | null;
  /** The picture the member uploaded for this server (GEL-94); null for
   * none, which shows `avatar_url`. `memberPicture` reads both. */
  server_avatar_url: string | null;
};

/** A bot as the server settings list it (GEL-292); its roles are its member
 * row's. */
export type Bot = {
  user_id: string;
  name: string;
  avatar_url: string | null;
  /** `null` once the account of whoever created it is deleted. */
  created_by: { id: string; name: string } | null;
  created_at: string;
  /** To a few minutes; `null` before its token's first use. */
  last_used_at: string | null;
};

/** An address another service posts to (GEL-337), as the settings list it. */
export type Webhook = {
  /** Also the author id of its messages. */
  id: string;
  channel_id: string;
  name: string;
  avatar_url: string | null;
  /** Its `@everyone`, `@here` and roles mention people. */
  allow_mentions: boolean;
  /** The last characters of its address. */
  token_end: string;
  /** `null` once the account of whoever created it is deleted. */
  created_by: { id: string; name: string } | null;
  created_at: string;
};

/** A webhook just made, or given a new address: the one answer with it. */
export type NewWebhook = Webhook & { token: string };

/** What a member shows in one server in place of their account's values
 * (GEL-91, GEL-94); null for the account's. */
export type ServerProfile = {
  nickname: string | null;
  avatar_url: string | null;
  banner_url: string | null;
  bio: string | null;
  pronouns: string | null;
};

/** The parts of a server profile that member rows carry. */
export type ServerLook = Pick<Member, "nickname" | "server_avatar_url">;

/** The twelve colours a role can show (GEL-323). */
export type PaletteColor =
  | "amber"
  | "blue"
  | "green"
  | "pink"
  | "violet"
  | "coral"
  | "red"
  | "yellow"
  | "lime"
  | "teal"
  | "indigo"
  | "fuchsia";

/** A role's colour as the API stores it: a palette colour, or "none" for a
 * role without one. `paletteColor` in roles.ts tells which. */
export type RoleColor = PaletteColor | "none";

/** A custom role. "Alle Mitglieder" (`member_permissions`) and the owner
 * are fixed and never one of these. */
export type ServerRole = {
  id: string;
  server_id: string;
  name: string;
  color: RoleColor;
  /** The second colour of a gradient from `color` (GEL-82): a palette
   * colour other than `color`, never with "none". */
  color2: PaletteColor | null;
  /** One standard emoji shown after the names of its holders (GEL-82). */
  icon: string | null;
  permissions: Permission[];
  position: number;
  /** "In der Mitgliederliste getrennt anzeigen" (GEL-321): online holders
   * are listed under the role. */
  hoist: boolean;
  /** "Jeder darf diese Rolle erwähnen" (GEL-107): anyone may mention it;
   * else only who may use `@everyone`. */
  mentionable: boolean;
  /** "Mitglieder können diese Rolle selbst wählen" (GEL-163): only a role
   * without permissions, and it gives its holders no rank. */
  self_assignable: boolean;
  /** What members read next to the role when they choose (GEL-163);
   * null for nothing. */
  description: string | null;
  created_at: string;
};

/** One of a server's own emoji (GEL-349). */
export type ServerEmoji = {
  id: string;
  /** Two to 32 letters, digits and underscores; no other emoji of the server
   * has it, whatever the case. */
  name: string;
  url: string;
  /** Null once the uploader left the server. */
  uploader_id: string | null;
  created_at: string;
};

export type ServerDetail = Server & {
  categories: Category[];
  channels: Channel[];
  members: Member[];
  /** Custom roles, by position. */
  roles: ServerRole[];
  /** By name. */
  emoji: ServerEmoji[];
  /** The text at the top of the overview (GEL-156); null for none. */
  welcome: Welcome | null;
  /** How strangers join while they find the server in the directory
   * (GEL-168), `null` while they do not. */
  directory_join_mode: JoinMode | null;
  /** The rules (GEL-160); null for none. */
  rules: Rules | null;
  /** Client-only: this is what the device kept (saved/sync.ts), with only a
   * few of `members`; the server has not answered yet. */
  saved?: true;
  /** The channels whose content warning the caller has not confirmed yet
   * (GEL-264). Absent from a v0.31 server: none (remove in v0.33). */
  channel_notices?: string[];
  /** The server has forum channels (GEL-272). Absent from a v0.31 server:
   * nothing offers one (remove in v0.33). */
  forums?: boolean;
  /** The server has webhooks (GEL-337). Absent from a v0.31 server (remove in
   * v0.33). */
  webhooks?: boolean;
};

export type Rules = {
  /** A message's text, in wire form; it mentions nobody. */
  text: string;
  /** New members accept them before they take part. */
  required: boolean;
  /** What a member accepts; "Alle erneut fragen" raises it. */
  version: number;
};

/** What someone who may manage the server wrote for its overview. */
export type Welcome = {
  /** A message's text, in wire form; it mentions nobody. */
  text: string;
  /** When the text last changed. */
  updated_at: string;
};

export type Invite = {
  code: string;
  server_id: string;
  created_by: string;
  created_at: string;
  expires_at: string | null;
  max_uses: number | null;
  uses: number;
  /** Who made the link; read from the account, so it stays after they left. */
  creator_name: string;
  creator_avatar_url: string | null;
  /** The custom roles on the link (GEL-127), by position. */
  role_ids: string[];
  /** Its creator may let people in (GEL-153): the link does so even while
   * the server asks for approval. */
  admits_directly: boolean;
};

export type InvitePreview = {
  code: string;
  server: {
    id: string;
    name: string;
    icon_url?: string | null;
    banner_url: string | null;
    description: string;
    member_count: number;
  };
  expires_at: string | null;
  /** The caller is already in this server. */
  member: boolean;
  /** The link leads to a request to join (GEL-153); `null` where it lets
   * the caller in. */
  approval: InviteApproval | null;
};

/** What a request to join has to say, and the caller's own request while it
 * stands in the way of a new one. */
export type InviteApproval = Pick<
  Listing,
  "request_prompt" | "message_required" | "request" | "retry_at"
>;

/** What an invite tells without a session (GEL-123). */
export type PublicInvitePreview = {
  code: string;
  server: {
    name: string;
    icon_url: string | null;
    banner_url: string | null;
    description: string;
    member_count: number;
  };
  expires_at: string | null;
  /** The link leads to a request to join (GEL-153). */
  needs_approval: boolean;
};

export type CreateChannelInput = {
  name: string;
  kind: ChannelKind;
  category_id: string | null;
  /** Who sees it: `limited` with these roles and single members (GEL-99);
   * absent: everyone. */
  limited?: boolean;
  role_ids?: string[];
  member_ids?: string[];
  /** Who writes (text) or speaks (voice): `send_limited` with these roles;
   * absent: everyone who sees it. */
  send_limited?: boolean;
  send_role_ids?: string[];
  /** Voice channels only, saved right after creating it, which takes
   * neither. */
  user_limit?: number | null;
  audio_quality?: ChannelAudioQuality;
  /** Empty for none. */
  topic?: string;
  /** Empty for none. */
  content_warning?: ContentWarning | "";
};

export type CreateCategoryInput = {
  name: string;
  /** The lists as on a channel, without single members: a list left out
   * is open; `limited` with no roles is "Nur Inhaber" (GEL-99). */
  limited?: boolean;
  role_ids?: string[];
  send_limited?: boolean;
  send_role_ids?: string[];
};

export type UpdateCategoryInput = {
  name?: string;
  /** Empty with a new name: it is no starter category any more. */
  starter_key?: "";
  /** As on a channel, without single members: a list left out stays as
   * it is. */
  limited?: boolean;
  role_ids?: string[];
  send_limited?: boolean;
  send_role_ids?: string[];
};

export type UpdateChannelInput = {
  name?: string;
  /** Empty with a new name: it is no starter channel any more. */
  starter_key?: "";
  /** `null` detaches the channel from its category. */
  category_id?: string | null;
  /** Who sees it (GEL-99): a field left out keeps its value; without
   * `limited` the channel is limited when a list is not empty. `limited`
   * with both lists empty is "Nur Inhaber". */
  limited?: boolean;
  role_ids?: string[];
  member_ids?: string[];
  /** Who writes or speaks, by the same rules: `send_limited` with no
   * `send_role_ids` is "Nur Administratoren". */
  send_limited?: boolean;
  send_role_ids?: string[];
  /** Voice channels only (GEL-158); `null` lifts the limit. */
  user_limit?: number | null;
  audio_quality?: ChannelAudioQuality;
  /** Empty for none. */
  topic?: string;
  /** Empty for none. */
  content_warning?: ContentWarning | "";
  /** Forums only (GEL-272). */
  require_tag?: boolean;
};

export type UpdateServerInput = {
  name?: string;
  /** Empty for none, which a server in the directory cannot have. */
  description?: string;
  member_permissions?: Permission[];
  default_notify_level?: ServerNotifyLevel;
  /** Empty for none. */
  afk_channel_id?: string;
  afk_timeout_s?: number;
  /** Empty for none. */
  system_channel_id?: string;
  /** The text of `welcome`; empty for none. */
  welcome_text?: string;
  /** These three are the owner's alone (GEL-153). */
  join_approval?: boolean;
  /** Empty for none. */
  join_request_prompt?: string;
  join_message_required?: boolean;
  /** The text of `rules`; empty for none. */
  rules_text?: string;
  rules_required?: boolean;
  /** Turned on, it takes the server out of the directory (GEL-264). */
  adult?: boolean;
  /** `#rrggbb`, empty for none (GEL-232). */
  accent?: string;
};

export type CreateInviteInput = {
  max_uses?: number;
  expires_in_hours?: number;
  /** The custom roles whoever joins gets (GEL-127); needs
   * `manage_server`. */
  role_ids?: string[];
};

export type Ban = {
  user_id: string;
  name: string;
  avatar_url: string | null;
  /** Who issued the ban; `null` once their account is deleted. */
  banned_by: string | null;
  banned_at: string;
  /** The issuer's name; `null` once their account is deleted (GEL-118). */
  banned_by_name: string | null;
  /** Why, if the moderator said (GEL-118). */
  reason: string | null;
};

/** How a member joined (GEL-166), from `GET /servers/{id}/members/joins`,
 * which only moderators read. A member it does not list joined before
 * v0.20: the source is unknown. */
export type MemberJoin =
  | {
      user_id: string;
      via: "invite";
      invite_code: string;
      /** `null` once the inviter's account is deleted. */
      invited_by: { id: string; name: string } | null;
    }
  | {
      user_id: string;
      via: "directory" | "request" | "created";
      invite_code: null;
      invited_by: null;
    };

/** A server's spam limits (GEL-154): `manage_server` changes them, and
 * `moderate_members` reads them for `flagged_members`. */
export type ServerSafetyInput = {
  /** Distinct mentions a message may have, 5 to 100; `null` for no limit. */
  mention_limit: number | null;
  /** Stored trimmed and lower-case; a name containing one cannot join. */
  blocked_name_words: string[];
  /** How long a new member waits before writing, reacting or joining
   * voice (GEL-157); `null` for no wait. */
  wait_minutes: WaitMinutes | null;
  /** How old an account must be before its member may write, react or
   * join voice (GEL-157); `null` for any age. */
  min_account_age_days: AccountAgeDays | null;
};

/** The waiting periods a server may set (GEL-157): 5 and 10 minutes, an
 * hour, a day. */
export type WaitMinutes = 5 | 10 | 60 | 1440;
/** The account ages a server may ask for (GEL-157): a day, a week. */
export type AccountAgeDays = 1 | 7;

export type ServerSafety = ServerSafetyInput & {
  /** Members whose name contains a blocked word. */
  flagged_members: string[];
  /** The running pause of joins, as on `Server` (GEL-157). */
  joins_pause?: JoinsPause | null;
};

export type CreateRoleInput = {
  name: string;
  color: RoleColor;
  permissions?: Permission[];
  hoist?: boolean;
  mentionable?: boolean;
};

/** Full replacement of the fields given. `""` clears `color2`, `icon`
 * (GEL-82) and `description` (GEL-163). */
export type UpdateRoleInput = {
  name?: string;
  color?: RoleColor;
  color2?: PaletteColor | "";
  icon?: string;
  permissions?: Permission[];
  hoist?: boolean;
  mentionable?: boolean;
  self_assignable?: boolean;
  description?: string;
};

export type MemberRoles = {
  user_id: string;
  role_ids: string[];
};

/** Members a role is given to and taken from in one request (GEL-88). */
export type RoleMembersChange = {
  roleId: string;
  add: string[];
  remove: string[];
};

/** Every holder of the role after the change, sorted by user id. */
export type RoleMembers = {
  role_id: string;
  user_ids: string[];
};

/** The kinds of the audit log's filter (GEL-140): the part of an
 * action before the dot. */
export type AuditKind =
  "member" | "role" | "category" | "channel" | "invite" | "server" | "message";

/** Someone an audit entry names; `null` in its place once the account was
 * deleted. */
export type AuditPerson = {
  id: string;
  name: string;
  avatar_url: string | null;
};

/** A field's value before or after an edit. */
export type AuditValue = string | number | boolean | null | string[];

/** One management action of a server, as `GET /servers/{id}/audit` lists
 * it (GEL-140). */
export type AuditEntry = {
  id: number;
  /** `<kind>.<verb>`; a newer server may send one this client lacks. */
  action: string;
  /** Who did it; `null` once that account was deleted. */
  actor: AuditPerson | null;
  /** The account acted on: `null` when the action names none, or names a
   * deleted one. */
  user: AuditPerson | null;
  /** The channel, category, role or invite, named as it was then. An
   * invite has no id; its name is the code. */
  target: { id: string | null; name: string } | null;
  /** On edits only: each changed field. */
  changes: Record<string, { old: AuditValue; new: AuditValue }> | null;
  reason: string | null;
  created_at: string;
};

/** Newest first; `next` is the `before` of the following page, `null` on
 * the last. */
export type AuditPage = { entries: AuditEntry[]; next: number | null };

/** The audit log's filter: one person, one kind, or both. */
export type AuditFilter = { actor?: string; kind?: AuditKind };

/** Who sees a category or channel of a layout and who writes or speaks
 * there: places in `Layout.roles`, or `null` for everyone. */
type LayoutAccess = { seen_by: number[] | null; talk_by: number[] | null };

/** A server's structure on its own (GEL-142): what a starter layout or a
 * template link holds. It carries no ids; roles and categories go by their
 * place. Only what the clients show is named here. */
export type Layout = {
  /** Highest first. */
  roles: {
    name: string;
    color: RoleColor;
    icon: string | null;
    permissions: Permission[];
  }[];
  categories: (LayoutAccess & { name: string; starter_key?: string })[];
  channels: (LayoutAccess & {
    name: string;
    starter_key?: string;
    kind: ChannelKind;
    /** A forum's (GEL-272). */
    tags?: Pick<ForumTag, "name" | "emoji">[];
    /** Its place in `categories`. */
    category: number | null;
  })[];
};

/** One of the server's starter layouts, in the account's language. */
export type StarterLayout = { id: string; name: string; layout: Layout };

/** A server's template link; `updated_at` is its last sync. */
export type TemplateLink = {
  code: string;
  created_at: string;
  updated_at: string;
};

/** A number of the statistics; `null` stands for 1 or 2, which the server
 * does not tell apart (GEL-288). */
export type StatsCount = number | null;

export type StatsWeek = {
  /** Its Monday in UTC, "2026-12-21". */
  week: string;
  joins: StatsCount;
  leaves: StatsCount;
  requests: StatsCount;
  active_members: StatsCount;
};

/** One of the busiest channels, with its messages or voice minutes. */
export type BusyChannel = { channel_id: string; count: StatsCount };

export type ServerStats = {
  since: string;
  /** Up to twelve, oldest first; the last one still runs. */
  weeks: StatsWeek[];
  /** Whether the join requests say anything about this server. */
  takes_requests: boolean;
  /** Of the last four weeks, busiest first. */
  text_channels: BusyChannel[];
  voice_channels: BusyChannel[];
};

export type OwnTemplate = {
  template: TemplateLink | null;
  /** The server as it stands: what a link made or synced now holds. */
  layout: Layout;
};

export type TemplatePreview = {
  code: string;
  updated_at: string;
  layout: Layout;
};
