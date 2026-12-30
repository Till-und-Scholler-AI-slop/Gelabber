// The made-up API of the smoke scripts that run the built app without a
// server: one server as the API sends it, its people and channels, and the
// answers every page of the app asks for. A script answers its own paths
// first.

export const id = (n) =>
  `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
export const SERVER = id(101);
export const AT = "2026-01-01T00:00:00Z";

export const person = (userId, name) => ({
  id: userId,
  name,
  avatar_url: null,
});

export const channel = (channelId, name, kind) => ({
  id: channelId,
  server_id: SERVER,
  category_id: null,
  name,
  kind,
  created_at: AT,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});

/** A member as `GET /api/servers/{id}` lists them. */
export const member = (userId, name, patch = {}) => ({
  user_id: userId,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  joined_at: AT,
  deactivated: false,
  bot: false,
  status_text: null,
  accent_color: null,
  avatar_decoration: null,
  role_ids: [],
  role: "member",
  ...patch,
});

/** The server as `GET /api/servers` lists it; its members hold what the
 * signed-in user does. */
export const serverRow = ({ name, owner_id, role, permissions }) => ({
  id: SERVER,
  name,
  owner_id,
  icon_url: null,
  created_at: AT,
  role,
  permissions,
  member_permissions: permissions,
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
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
  whiteboard: true,
  webhooks: true,
});

export const serverDetail = (server, channels, members) => ({
  ...server,
  categories: [],
  channels,
  members,
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

const EMPTY_LISTS = [
  "/api/dms",
  "/api/dms/requests",
  "/api/messages/unread",
  "/api/notification-settings",
  "/api/category-notification-settings",
  "/api/users/me/blocks",
];

/** The answer to what every page asks for, else undefined. `user` is who is
 * signed in, as `person` gives them. */
export function commonAnswer(path, { user, server, detail }) {
  if (path === "/api/auth/session")
    return {
      user: {
        ...user,
        email: `${user.name.toLowerCase()}@example.test`,
        username: user.name.toLowerCase(),
        username_chosen: true,
        created_at: AT,
        bio: null,
        pronouns: null,
        status_text: null,
        accent_color: null,
        banner_color: null,
        banner_url: null,
        avatar_decoration: null,
        locale: "de",
      },
      csrf_token: "a".repeat(64),
      operator: false,
    };
  if (path === "/api/servers") return [server];
  if (path === `/api/servers/${SERVER}`) return detail;
  if (EMPTY_LISTS.includes(path)) return [];
  // The DM button counts the requests that wait (GEL-242).
  if (path === "/api/friends")
    return { friends: [], incoming: [], outgoing: [] };
  if (path === "/api/notification-privacy")
    return { hide_content: false, reactions: "dms", live_notices: true };
  if (path === "/api/me/themes/v2")
    return {
      version: 2,
      revision: 1,
      active: "dark",
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: [],
    };
  return undefined;
}
