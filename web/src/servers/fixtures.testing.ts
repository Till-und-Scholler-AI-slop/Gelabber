// For tests: a server, its channels, roles and members as the API sends them,
// with nothing set. A test names only the fields it is about.
import type {
  Channel,
  Member,
  Server,
  ServerDetail,
  ServerRole,
} from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";

type Named = Pick<Server, "id" | "name" | "owner_id">;

/** A server in the list, seen by a member without any rights. */
export const fakeServer = (patch: Named & Partial<Server>): Server => ({
  created_at,
  banner_url: null,
  description: "",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  ...patch,
});

/** The same server opened: without channels, members and roles. */
export const fakeServerDetail = (
  patch: Named & Partial<ServerDetail>,
): ServerDetail => ({
  ...fakeServer(patch),
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  rules: null,
  channel_notices: [],
  ...patch,
});

/** A text channel of server "s1", open to everyone and called by its id. */
export const fakeChannel = (
  id: string,
  patch: Partial<Channel> = {},
): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
  ...patch,
});

/** A role of server "s1" that grants nothing. */
export const fakeRole = (
  id: string,
  name: string,
  patch: Pick<ServerRole, "position"> & Partial<ServerRole>,
): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
  ...patch,
});

/** A member without roles, called `name` in lower case. */
export const fakeMember = (
  user_id: string,
  name: string,
  patch: Partial<Member> = {},
): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  joined_at: created_at,
  role: "member",
  role_ids: [],
  deactivated: false,
  bot: false,
  nickname: null,
  server_avatar_url: null,
  ...patch,
});
