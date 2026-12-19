// The nineteen coarse flags (issue #4, `moderate_members` since v0.10,
// `administrator` since GEL-319, `create_invites` since GEL-327,
// `add_reactions`, `embed_links` and `read_history` since GEL-329, `speak`,
// `camera` and `voice_activity` since GEL-84, `view_channels` since
// GEL-103, `pin_messages` since GEL-116), in the API's canonical order, with the key of the copy the
// settings page shows (`serverSettings` `permission.<key>.label` / `.hint`).
// Mirrors `backend/api/src/servers/permissions.rs`.

import type { Permission, Server } from "./types.ts";

export const PERMISSIONS = [
  { id: "administrator", key: "administrator" },
  { id: "view_channels", key: "viewChannels" },
  { id: "manage_server", key: "manageServer" },
  { id: "moderate_members", key: "moderateMembers" },
  { id: "create_invites", key: "createInvites" },
  { id: "manage_channels", key: "manageChannels" },
  { id: "manage_messages", key: "manageMessages" },
  { id: "pin_messages", key: "pinMessages" },
  { id: "mention_everyone", key: "mentionEveryone" },
  { id: "send_messages", key: "sendMessages" },
  { id: "send_files", key: "sendFiles" },
  { id: "add_reactions", key: "addReactions" },
  { id: "embed_links", key: "embedLinks" },
  { id: "read_history", key: "readHistory" },
  { id: "join_voice", key: "joinVoice" },
  { id: "speak", key: "speak" },
  { id: "camera", key: "camera" },
  { id: "voice_activity", key: "voiceActivity" },
  { id: "go_live", key: "goLive" },
] as const satisfies ReadonlyArray<{ id: Permission; key: string }>;

export const ALL_PERMISSIONS: Permission[] = PERMISSIONS.map((p) => p.id);

/** The flags "Alle Mitglieder" may hold: all but `administrator`, which only
 * a custom role carries. */
export const MEMBER_PERMISSIONS = PERMISSIONS.filter(
  (p) => p.id !== "administrator",
);

/** The flags a holder of `set` acts with: every flag with `administrator`,
 * else the set, in canonical order. */
export function effectiveSet(set: Iterable<Permission>): Permission[] {
  const flags = normalisePermissions(set);
  return flags.includes("administrator") ? [...ALL_PERMISSIONS] : flags;
}

/** Does the signed-in user hold `permission` in `server`? Owner: always.
 * `permissions` is already the union of "Alle Mitglieder" and the roles. */
export function can(
  server: Pick<Server, "role" | "permissions"> | undefined,
  permission: Permission,
): boolean {
  if (!server) return false;
  return server.role === "owner" || server.permissions.includes(permission);
}

/** Canonical order, no duplicates — what the API would echo back. */
export function normalisePermissions(set: Iterable<Permission>): Permission[] {
  const wanted = new Set(set);
  return ALL_PERMISSIONS.filter((p) => wanted.has(p));
}

/** Whether the signed-in user sees any channel at all (GEL-103): the owner,
 * administrators and who holds `view_channels`. */
export function seesChannels(
  server: Pick<Server, "role" | "permissions">,
): boolean {
  return can(server, "view_channels") || can(server, "administrator");
}

/** Who pins and unpins messages (GEL-116); deleting them includes it. */
export const mayPin = (server: Pick<Server, "role" | "permissions">) =>
  can(server, "pin_messages") || can(server, "manage_messages");

/** Who may pause joins to the server and resume them (GEL-157). */
export const mayPauseJoins = (server: Pick<Server, "role" | "permissions">) =>
  can(server, "manage_server") || can(server, "moderate_members");
