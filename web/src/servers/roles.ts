// Server roles (v0.10, #516), as pure helpers over a `ServerDetail`. The
// owner and "Alle Mitglieder" (`member_permissions`, held by every member)
// are fixed and no rows; custom roles are `server.roles`, by position.
// Mirrors `backend/api/src/servers/membership.rs`.

import type { FieldCode } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { formatList } from "../i18n/format.ts";
import {
  ALL_PERMISSIONS,
  can,
  effectiveSet,
  normalisePermissions,
} from "./permissions.ts";
import {
  ROLE_NAME_MAX,
  validateRoleDescription,
  validateRoleName,
} from "./rules.ts";
import type {
  Channel,
  Member,
  PaletteColor,
  Permission,
  RoleColor,
  ServerDetail,
  ServerRole,
  UpdateRoleInput,
} from "./types.ts";

/** The twelve palette colours, in the order "Neue Rolle" hands them out. */
export const PALETTE_COLORS: readonly PaletteColor[] = [
  "amber",
  "blue",
  "green",
  "pink",
  "violet",
  "coral",
  "red",
  "yellow",
  "lime",
  "teal",
  "indigo",
  "fuchsia",
];

/** The colour swatches of the role editor: the palette, then "Keine
 * Farbe". */
export const ROLE_COLORS: readonly RoleColor[] = [...PALETTE_COLORS, "none"];

const PALETTE = new Set<string>(PALETTE_COLORS);

function inPalette(color: string): color is PaletteColor {
  return PALETTE.has(color);
}

/** The colour a role or a name shows, or `null` for "none", for none at
 * all, and for a colour a newer server knows and this client does not. */
export function paletteColor(
  color: string | null | undefined,
): PaletteColor | null {
  return color && inPalette(color) ? color : null;
}

/** Custom roles of a server and the role ids of a member. */
export const ROLES_MAX = 50;

type Roles = Pick<ServerDetail, "roles">;

function byPosition(a: ServerRole, b: ServerRole): number {
  return a.position - b.position || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}

/** How many hold each role: the owner is one, "Alle Mitglieder" everyone,
 * a custom role whoever has its id. */
export function roleCounts(server: Pick<ServerDetail, "members" | "roles">): {
  owner: number;
  base: number;
  roles: Record<string, number>;
} {
  const counts: Record<string, number> = {};
  for (const role of server.roles) counts[role.id] = 0;
  for (const member of server.members) {
    for (const id of new Set(member.role_ids)) {
      if (id in counts) counts[id] = (counts[id] ?? 0) + 1;
    }
  }
  return { owner: 1, base: server.members.length, roles: counts };
}

/** The member's custom roles, in position order. Unknown ids are skipped. */
export function rolesOf(
  member: { role_ids: readonly string[] },
  server: Roles,
): ServerRole[] {
  const held = new Set(member.role_ids);
  return server.roles.filter((role) => held.has(role.id)).sort(byPosition);
}

/** The role the member is listed under while online (GEL-321): their
 * highest role shown apart in the member list. */
export function groupRole(
  member: Pick<Member, "role_ids">,
  server: Roles,
): ServerRole | null {
  return rolesOf(member, server).find((role) => role.hoist) ?? null;
}

/** Whether the member may see the channel, the rule of `Membership::sees`:
 * the owner and administrators see everything; everyone else needs
 * `view_channels` (GEL-103), and then sees a channel that is not limited,
 * and a limited one through one of its roles or among its single members
 * (GEL-99). */
export function seesChannel(
  member: Pick<Member, "user_id" | "role" | "role_ids">,
  channel: ChannelAccess,
  server: FlagServer,
): boolean {
  const flags = effectivePermissions(member, server);
  if (flags.includes("administrator")) return true;
  if (!flags.includes("view_channels")) return false;
  if (!channel.limited) return true;
  if (channel.member_ids?.includes(member.user_id)) return true;
  return member.role_ids.some((id) => channel.role_ids.includes(id));
}

/** What decides who sees a channel. `member_ids` is absent from a server
 * before v0.19: no single members. */
type ChannelAccess = Pick<Channel, "limited" | "role_ids" | "member_ids">;

/**
 * A channel's role lists: who sees it ("Zugriff"), and who writes in a text
 * channel ("Schreiben") or speaks in a voice channel ("Sprechen", GEL-92).
 */
export type RoleList = "see" | "write" | "speak";

/** What a role list's field reads: everyone ("Alle Mitglieder", or "Alle,
 * die den Kanal sehen"), the role names in position order and then the
 * single members' names, or for a list with neither who is left ("Nur
 * Inhaber", "Nur Administratoren"). Deleted roles and members who left are
 * skipped. */
export function roleListSummary(
  list: RoleList,
  selection: AccessSelection,
  server: Pick<ServerDetail, "roles" | "members">,
): string {
  if (selection === null)
    return translate(rolesCatalog, list === "see" ? "base" : "everyoneWhoSees");
  return (
    accessNames(selection, server) ??
    translate(rolesCatalog, list === "see" ? "ownerOnly" : "adminsOnly")
  );
}

/** A limited list's role names in position order, then its single
 * members' names, joined; `null` when neither is left. */
export function accessNames(
  selection: LimitedAccess,
  server: Pick<ServerDetail, "roles" | "members">,
): string | null {
  const names = [
    ...rolesOf({ role_ids: selection.roles }, server).map((r) => r.name),
    ...selection.members.flatMap((id) => {
      const member = server.members.find((m) => m.user_id === id);
      return member ? [member.name] : [];
    }),
  ];
  return names.length > 0 ? names.join(", ") : null;
}

/** The "Alle Mitglieder" row of an access selection. */
export const BASE_ROLE = "base";

/** The row for who is left without roles: "Nur Inhaber" (who sees it),
 * "Nur Administratoren" (who writes or speaks). */
export const NONE_LEFT = "none";

/** A limited role list: its roles, and for who sees a channel its single
 * members (GEL-99). Both empty: only the owner and administrators. A
 * category's lists (GEL-95) never hold members. */
export type LimitedAccess = { roles: string[]; members: string[] };

/**
 * A channel's or category's role list as its field edits it: `null` is
 * everyone ("Alle Mitglieder", "Alle, die den Kanal sehen"), else who it is
 * limited to. Who writes or speaks never holds members.
 */
export type AccessSelection = LimitedAccess | null;

/** Who sees the channel, or new channels of a category (GEL-95), as the
 * field edits it. A category has no single members. */
export function accessOf(
  of: Partial<Pick<Channel, "limited" | "role_ids" | "member_ids">>,
): AccessSelection {
  return of.limited
    ? { roles: [...(of.role_ids ?? [])], members: [...(of.member_ids ?? [])] }
    : null;
}

/** Who writes or speaks in the channel (GEL-92), or in new channels of a
 * category, as the field edits it. */
export function sendAccessOf(
  of: Pick<Channel, "send_limited" | "send_role_ids">,
): AccessSelection {
  return of.send_limited
    ? { roles: [...(of.send_role_ids ?? [])], members: [] }
    : null;
}

/** The channel a selection describes, to ask who would see it. */
export function accessChannel(selection: AccessSelection): ChannelAccess {
  return {
    limited: selection !== null,
    role_ids: selection?.roles ?? [],
    member_ids: selection?.members ?? [],
  };
}

/**
 * One click in a role list's checklist. "Alle Mitglieder" clears the
 * limits; "Nur Inhaber" (`NONE_LEFT`) keeps only the owner and the
 * administrators; a role is added or taken away. Unchecking the last role
 * leaves the list limited, never open to everyone.
 */
export function toggleAccess(
  selection: AccessSelection,
  id: string,
): AccessSelection {
  if (id === BASE_ROLE) return null;
  if (id === NONE_LEFT) return { roles: [], members: [] };
  if (selection === null) return { roles: [id], members: [] };
  return { ...selection, roles: toggleId(selection.roles, id) };
}

/** A single member added to a limited list, or taken off it. */
export function toggleAccessMember(
  selection: LimitedAccess,
  userId: string,
): LimitedAccess {
  return { ...selection, members: toggleId(selection.members, userId) };
}

/** Whether "Nur Inhaber" or "Nur Administratoren" is checked. */
export function noneLeft(selection: AccessSelection): boolean {
  return (
    selection !== null &&
    selection.roles.length === 0 &&
    selection.members.length === 0
  );
}

/** Whether two lists hold the same ids, in any order. */
export const sameIds = (a: readonly string[], b: readonly string[]) => {
  const held = new Set(a);
  return held.size === new Set(b).size && b.every((id) => held.has(id));
};

/** Whether two access selections allow the same people. */
export function sameAccess(a: AccessSelection, b: AccessSelection): boolean {
  if (a === null || b === null) return a === b;
  return sameIds(a.roles, b.roles) && sameIds(a.members, b.members);
}

/** The members who see the channel, as the `@…` suggestions and the
 * member list offer them. */
export function membersWhoSee(
  server: FlagServer & Pick<ServerDetail, "members">,
  channel: ChannelAccess,
): Member[] {
  return server.members.filter((member) =>
    seesChannel(member, channel, server),
  );
}

/** Why a member sees every channel: as the owner or as an administrator. */
export function seesAll(
  member: Pick<Member, "user_id" | "role" | "role_ids">,
  server: Pick<ServerDetail, "owner_id" | "roles">,
): "owner" | "admin" | null {
  if (isOwner(member, server)) return "owner";
  return rolesOf(member, server).some((role) =>
    role.permissions.includes("administrator"),
  )
    ? "admin"
    : null;
}

/** How many single members a channel takes (`member_ids` in the API). */
export const ACCESS_MEMBERS_MAX = 200;

/** Whom "Einzelne Mitglieder" offers (GEL-99): the members whose name the
 * search finds and who would not see the channel otherwise, through the
 * owner, an administrator role, a chosen role or being added already, but
 * would once added: not those without `view_channels` (GEL-103). */
export function accessCandidates(
  selection: LimitedAccess,
  server: FlagServer & Pick<ServerDetail, "members">,
  query: string,
): Member[] {
  const channel = accessChannel(selection);
  return server.members.filter(
    (member) =>
      !seesChannel(member, channel, server) &&
      effectivePermissions(member, server).includes("view_channels") &&
      matchesQuery(member.name, query),
  );
}

/** Whether the signed-in user talks in a channel (GEL-92): writes in a text
 * channel, speaks in a voice channel. Where they do not, `roles` names the
 * roles that do, in position order, for "Nur … können hier …". */
export type Talk = { talks: true } | { talks: false; roles: string[] };

/** Talks: where nothing stops the user. */
export const TALKS: Talk = { talks: true };

/**
 * Whether the signed-in user `userId` talks in the channel, the server's
 * rule: the owner and administrators always, everyone where the channel is
 * not `send_limited`, else holders of one of its `send_role_ids`. A channel
 * of a server before v0.19 has no list: everyone talks. The server-wide
 * flags (`send_messages`, `speak`) apply on top and are not asked here.
 */
export function talksIn(
  server: Pick<ServerDetail, "role" | "permissions" | "members" | "roles">,
  userId: string | null | undefined,
  channel: Pick<Channel, "send_limited" | "send_role_ids">,
): Talk {
  if (!channel.send_limited || can(server, "administrator")) return TALKS;
  const allowed = channel.send_role_ids ?? [];
  const own = server.members.find((m) => m.user_id === userId);
  if (own?.role_ids.some((id) => allowed.includes(id))) return TALKS;
  return {
    talks: false,
    roles: rolesOf({ role_ids: allowed }, server).map((role) => role.name),
  };
}

/** "Nur Moderation und Team können hier schreiben.", or "Nur
 * Administratoren …" where no role is left: why the user does not write or
 * speak in a channel (GEL-92). */
export function onlyRolesNote(
  list: Exclude<RoleList, "see">,
  roles: readonly string[],
): string {
  if (roles.length === 0)
    return translate(
      rolesCatalog,
      list === "write" ? "onlyAdminsWrite" : "onlyAdminsSpeak",
    );
  return translate(rolesCatalog, list === "write" ? "onlyWrite" : "onlySpeak", {
    roles: formatList(roles),
  });
}

/** Whether "Alle Mitglieder" grants the flag, so a custom role shows it on
 * and fixed ("über „Alle Mitglieder“"). */
export function inheritedFromBase(
  server: Pick<ServerDetail, "member_permissions">,
  permission: Permission,
): boolean {
  return server.member_permissions.includes(permission);
}

/** The colour for a new role: the first palette colour no role uses, else
 * amber; never "none". */
export function nextColor(server: Roles): PaletteColor {
  const used = new Set<RoleColor>(server.roles.map((role) => role.color));
  return PALETTE_COLORS.find((color) => !used.has(color)) ?? "amber";
}

/** `name`, or `name 2`, `name 3` … when a role already has it (names are
 * unique per server, ignoring case). */
export function nextRoleName(server: Roles, name: string): string {
  const taken = new Set(server.roles.map((role) => role.name.toLowerCase()));
  if (!taken.has(name.toLowerCase())) return name;
  for (let n = 2; ; n++) {
    const candidate = `${name} ${n}`;
    if (!taken.has(candidate.toLowerCase())) return candidate;
  }
}

/** `build(name)`, with `name` cut from the end (and trailing spaces
 * trimmed) until the whole fits `ROLE_NAME_MAX` characters. */
function fitRoleName(name: string, build: (name: string) => string): string {
  const kept = Array.from(name);
  let out = build(name);
  while (Array.from(out).length > ROLE_NAME_MAX && kept.length > 0) {
    kept.pop();
    out = build(kept.join("").trimEnd());
  }
  return out;
}

/**
 * The name of a role's copy (GEL-323): `copyName(name)`, "{name} (Kopie)" in
 * the interface's language, with the original name shortened so the whole
 * fits `ROLE_NAME_MAX`; numbered like `nextRoleName` when a role has it,
 * shortened again to fit with the number.
 */
export function duplicateRoleName(
  server: Roles,
  name: string,
  copyName: (name: string) => string,
): string {
  const taken = new Set(server.roles.map((role) => role.name.toLowerCase()));
  for (let n = 1; ; n++) {
    const number = n === 1 ? "" : ` ${n}`;
    const candidate = fitRoleName(name, (cut) => `${copyName(cut)}${number}`);
    if (!taken.has(candidate.toLowerCase())) return candidate;
  }
}

/** A member's effective flags: everything for the owner and administrators,
 * else the union of "Alle Mitglieder" and their roles, in canonical order. */
export function effectivePermissions(
  member: Pick<Member, "user_id" | "role" | "role_ids">,
  server: Pick<ServerDetail, "owner_id" | "member_permissions" | "roles">,
): Permission[] {
  if (member.role === "owner" || member.user_id === server.owner_id)
    return [...ALL_PERMISSIONS];
  return effectiveSet([
    ...server.member_permissions,
    ...rolesOf(member, server).flatMap((role) => role.permissions),
  ]);
}

/** The CSS colour of a role's dot or swatch (`--lr-role-*` in index.css).
 * The owner's dot is `--lr-accent`, the base role's `--lr-muted`. */
export function roleColorVar(color: PaletteColor): string {
  return `var(--lr-role-${color})`;
}

/** The owner's row in the roles editor; "Alle Mitglieder" is `BASE_ROLE`. */
export const OWNER_ROLE = "owner";

/** A change of a role's look (GEL-82) as `PATCH /api/roles/{id}` takes it:
 * `""` clears the second colour or the icon. */
export type LookPatch = Pick<UpdateRoleInput, "color" | "color2" | "icon">;

function lookOf(role: ServerRole): Required<LookPatch> {
  return {
    color: role.color,
    color2: paletteColor(role.color2) ?? "",
    icon: role.icon ?? "",
  };
}

/** Whether `patch` would leave the role's look as it is. */
export function sameLook(role: ServerRole, patch: LookPatch): boolean {
  const now = lookOf(role);
  return (Object.keys(patch) as (keyof LookPatch)[]).every(
    (field) => patch[field] === now[field],
  );
}

/** What undoes `patch`: the fields it changes, as `role` had them. */
export function lookBefore(role: ServerRole, patch: LookPatch): LookPatch {
  const before = lookOf(role);
  return Object.fromEntries(
    (Object.keys(patch) as (keyof LookPatch)[]).map((field) => [
      field,
      before[field],
    ]),
  );
}

/** A new first colour. A gradient it would break (no colour at all, or
 * the same as the second) goes with it: the role turns "Einfarbig". */
export function recolored(role: ServerRole, color: RoleColor): LookPatch {
  const color2 = paletteColor(role.color2);
  return color2 && (color === "none" || color === color2)
    ? { color, color2: "" }
    : { color };
}

/** The second colour "Verlauf" starts with: the palette's next one. */
export function secondColor(color: PaletteColor): PaletteColor {
  const next = (PALETTE_COLORS.indexOf(color) + 1) % PALETTE_COLORS.length;
  return PALETTE_COLORS[next] ?? "amber";
}

/** The role the editor opens on: the first custom role, else "Alle
 * Mitglieder". */
export function defaultRoleSelection(server: Roles): string {
  return [...server.roles].sort(byPosition)[0]?.id ?? BASE_ROLE;
}

/** Custom roles in the order the editor and the pickers list them. */
export function rolesInOrder(server: Roles): ServerRole[] {
  return [...server.roles].sort(byPosition);
}

/** The roles members choose themselves (GEL-163), in order. */
export function selfAssignableRoles(server: Roles): ServerRole[] {
  return rolesInOrder(server).filter((role) => role.self_assignable);
}

/** One switch flipped: the flags with `permission` added or taken away, in
 * canonical order. */
export function togglePermission(
  permissions: readonly Permission[],
  permission: Permission,
): Permission[] {
  return permissions.includes(permission)
    ? permissions.filter((p) => p !== permission)
    : normalisePermissions([...permissions, permission]);
}

/** One checkbox of a checklist (a member's roles, the members to add to a
 * role): the ids with `id` added or taken away. */
export function toggleId(ids: readonly string[], id: string): string[] {
  return ids.includes(id) ? ids.filter((other) => other !== id) : [...ids, id];
}

/** What "Neue Rolle" creates: the name (numbered when taken), the first
 * free colour and no flags. `name` is "Neue Rolle" in the interface's
 * language. */
export function newRoleInput(
  server: Roles,
  name: string,
): { name: string; color: PaletteColor; permissions: Permission[] } {
  return {
    name: nextRoleName(server, name),
    color: nextColor(server),
    permissions: [],
  };
}

/** The role name field: its text and the cached name it last took over. */
export type RoleNameField = { text: string; synced: string };

/**
 * The name field when the cached name changes (a rename elsewhere, or the
 * answer to one's own): an untouched field follows it, so a blur cannot
 * send the old name back; text typed since keeps its place.
 */
export function syncRoleName(
  field: RoleNameField,
  incoming: string,
): RoleNameField {
  const untouched =
    field.text === field.synced || field.text.trim() === incoming;
  return { text: untouched ? incoming : field.text, synced: incoming };
}

/** A rename typed into the name field: `null` when nothing changed, the
 * field code when the name is not allowed, else the name to save. */
export function roleRename(
  server: Roles,
  role: Pick<ServerRole, "id" | "name">,
  raw: string,
): { code: FieldCode } | { name: string } | null {
  const name = raw.trim();
  if (name === role.name) return null;
  const others = server.roles
    .filter((other) => other.id !== role.id)
    .map((other) => other.name);
  const code = validateRoleName(name, others);
  return code ? { code } : { name };
}

/** A description typed into its field (GEL-163): `null` when nothing
 * changed, the field code when it is not allowed, else what to save. */
export function roleDescriptionEdit(
  role: Pick<ServerRole, "description">,
  raw: string,
): { code: FieldCode } | { description: string } | null {
  const description = raw.trim();
  if (description === (role.description ?? "")) return null;
  const code = validateRoleDescription(description);
  return code ? { code } : { description };
}

// ---------------------------------------------------------------------------
// Rank (GEL-317). Mirrors `Rank` in `backend/api/src/servers/membership.rs`:
// the owner stands above every custom role, a lower `position` ranks higher,
// and a member without custom roles ranks below every role. A role members
// choose themselves (GEL-163) gives no rank. Only the owner is exempt from the checks below; the server refuses what they rule out.

export type Rank =
  { kind: "owner" } | { kind: "role"; position: number } | { kind: "base" };

type Person = Pick<Member, "user_id" | "role" | "role_ids">;
type RankServer = Pick<ServerDetail, "owner_id" | "roles">;
type FlagServer = Pick<
  ServerDetail,
  "owner_id" | "member_permissions" | "roles"
>;

/** Why a role, a switch or a delete is not the actor's to change; each is
 * the `roles.*` note the editor shows. */
export type RoleLock =
  | "lockedRank"
  | "notHeld"
  | "ownManageServer"
  | "ownerOnly"
  | "selfAssignableLock";

export type MoveDirection = "up" | "down";

function isOwner(member: Person, server: Pick<ServerDetail, "owner_id">) {
  return member.role === "owner" || member.user_id === server.owner_id;
}

/** The signed-in member of a cached server. Without their row (not yet
 * read), the list's role stands in with no custom roles. */
export function actorIn(
  server: Pick<ServerDetail, "members" | "role">,
  userId: string,
): Person {
  return (
    server.members.find((member) => member.user_id === userId) ?? {
      user_id: userId,
      role: server.role,
      role_ids: [],
    }
  );
}

export function rankOf(member: Person, server: RankServer): Rank {
  if (isOwner(member, server)) return { kind: "owner" };
  const top = rolesOf(member, server).find((role) => !role.self_assignable);
  return top ? { kind: "role", position: top.position } : { kind: "base" };
}

/** A rank as a number, the lower the higher. */
function rankValue(rank: Rank): number {
  if (rank.kind === "owner") return -Infinity;
  if (rank.kind === "role") return rank.position;
  return Infinity;
}

/** Whether the actor may edit, delete, assign or remove the role: the owner
 * always, else only a role ranked strictly below their highest one. */
export function outranksRole(
  actor: Person,
  role: Pick<ServerRole, "position">,
  server: RankServer,
): boolean {
  return rankValue(rankOf(actor, server)) < role.position;
}

/** Whether the actor ranks strictly above the member: nobody outranks
 * themselves or an equal, and a member without roles outranks nobody. */
export function outranksMember(
  actor: Person,
  target: Person,
  server: RankServer,
): boolean {
  return (
    actor.user_id !== target.user_id &&
    rankValue(rankOf(actor, server)) < rankValue(rankOf(target, server))
  );
}

/** Whether kick and ban reach the member: the actor holds
 * `moderate_members` and ranks above them, so never themselves or the
 * owner. */
export function mayModerate(
  server: Pick<
    ServerDetail,
    "role" | "permissions" | "owner_id" | "members" | "roles"
  >,
  userId: string,
  member: Person,
): boolean {
  return (
    can(server, "moderate_members") &&
    outranksMember(actorIn(server, userId), member, server)
  );
}

/** How many people the server has: its members without its bots. */
export const peopleCount = (server: Pick<ServerDetail, "members">) =>
  server.members.filter((member) => !member.bot).length;

/** Whether the actor may change a bot (GEL-292): one without roles, or one
 * they outrank. The section is there for `manage_server` alone. */
export function mayChangeBot(
  server: RankServer & Pick<ServerDetail, "members" | "role">,
  userId: string,
  bot: Person,
): boolean {
  return (
    bot.role_ids.length === 0 ||
    outranksMember(actorIn(server, userId), bot, server)
  );
}

/** Members one bulk ban, removal or role change takes at most (GEL-121). */
export const SELECTION_MAX = 50;

/**
 * Whom the members list lets the actor select (GEL-121): with a bulk action
 * to offer (`moderate_members` or `manage_server`), the members ranked
 * below them, the rule a kick, a ban and a role change all follow. Never
 * themselves, the owner or a bot (GEL-292), which nobody kicks or bans.
 */
export function maySelect(
  server: Pick<
    ServerDetail,
    "role" | "permissions" | "owner_id" | "members" | "roles"
  >,
  userId: string,
  member: Person & Pick<Member, "bot">,
): boolean {
  return (
    !member.bot &&
    (can(server, "moderate_members") || can(server, "manage_server")) &&
    outranksMember(actorIn(server, userId), member, server)
  );
}

/** Whether the actor may switch the flag on: the owner, or who holds it. */
export function canGrant(
  actor: Person,
  permission: Permission,
  server: FlagServer,
): boolean {
  return effectivePermissions(actor, server).includes(permission);
}

/** Whether the actor holds `manage_server` in this (maybe hypothetical)
 * state of the server. */
export function keepsManageServer(actor: Person, server: FlagServer): boolean {
  return effectivePermissions(actor, server).includes("manage_server");
}

/** Whether the change would take the actor's own `manage_server`. */
function losesManageServer(
  actor: Person,
  server: FlagServer,
  after: FlagServer,
  actorAfter: Person = actor,
): boolean {
  return (
    keepsManageServer(actor, server) && !keepsManageServer(actorAfter, after)
  );
}

/**
 * Whether the role can move one place: up when the actor outranks it and
 * the role above it, down when they outrank it and a role is below it (which
 * they then outrank too). The owner moves every role.
 */
export function canMove(
  actor: Person,
  role: Pick<ServerRole, "id">,
  direction: MoveDirection,
  server: RankServer,
): boolean {
  const order = rolesInOrder(server);
  const at = order.findIndex((r) => r.id === role.id);
  const other = order[direction === "up" ? at - 1 : at + 1];
  if (at < 0 || !other) return false;
  return (
    outranksRole(actor, order[at]!, server) &&
    outranksRole(actor, other, server)
  );
}

/** The role ids, highest first, with the role moved one place: the body of
 * `PUT /api/servers/{id}/roles/order`. */
export function moveRole(
  server: Roles,
  id: string,
  direction: MoveDirection,
): string[] {
  const ids = rolesInOrder(server).map((role) => role.id);
  const at = ids.indexOf(id);
  const to = direction === "up" ? at - 1 : at + 1;
  if (at < 0 || to < 0 || to >= ids.length) return ids;
  [ids[at], ids[to]] = [ids[to]!, ids[at]!];
  return ids;
}

/** `server` with the flags of a custom role, or of "Alle Mitglieder"
 * (`BASE_ROLE`), replaced. */
function withFlags<S extends FlagServer>(
  server: S,
  target: string,
  permissions: Permission[],
): S {
  return target === BASE_ROLE
    ? { ...server, member_permissions: permissions }
    : {
        ...server,
        roles: server.roles.map((role) =>
          role.id === target ? { ...role, permissions } : role,
        ),
      };
}

/** The flags of a custom role, or of "Alle Mitglieder" (`BASE_ROLE`). */
export function flagsOf(server: FlagServer, target: string): Permission[] {
  return target === BASE_ROLE
    ? server.member_permissions
    : (server.roles.find((role) => role.id === target)?.permissions ?? []);
}

/**
 * Why the actor may not flip a switch of a custom role or of "Alle
 * Mitglieder" (`BASE_ROLE`) they may edit: `ownerOnly` for `administrator`
 * unless they own the server, `selfAssignableLock` to switch one on while
 * members choose the role themselves, `notHeld` to switch on one they lack,
 * `ownManageServer` when switching off would take their own
 * `manage_server`; `null` when they may.
 */
export function switchLock(
  actor: Person,
  server: FlagServer,
  target: string,
  permission: Permission,
): RoleLock | null {
  const current = flagsOf(server, target);
  if (
    !current.includes(permission) &&
    server.roles.some((role) => role.id === target && role.self_assignable)
  )
    return "selfAssignableLock";
  if (permission === "administrator")
    return isOwner(actor, server) ? null : "ownerOnly";
  if (!current.includes(permission))
    return canGrant(actor, permission, server) ? null : "notHeld";
  const after = withFlags(
    server,
    target,
    togglePermission(current, permission),
  );
  return losesManageServer(actor, server, after) ? "ownManageServer" : null;
}

const VOICE_PERMISSIONS: readonly Permission[] = [
  "join_voice",
  "speak",
  "camera",
  "go_live",
];

/**
 * How many people the switch would cut from voice (GEL-325): when it turns
 * `join_voice`, `speak`, `camera` or `go_live` off on a custom role or "Alle Mitglieder"
 * (`BASE_ROLE`), the members other than the owner who sit in one of the
 * server's voice channels (`inVoice`, user id to seat, as the voice roster
 * keeps them) and hold the flag now but not after. The server cuts exactly
 * those (`access::after_change` in `backend/api/src/servers/access.rs`).
 */
export function voiceLosses(
  server: FlagServer & Pick<ServerDetail, "members">,
  inVoice: Readonly<Record<string, unknown>>,
  target: string,
  permission: Permission,
): number {
  const current = flagsOf(server, target);
  if (!VOICE_PERMISSIONS.includes(permission) || !current.includes(permission))
    return 0;
  const after = withFlags(
    server,
    target,
    togglePermission(current, permission),
  );
  return server.members.filter(
    (member) =>
      Object.hasOwn(inVoice, member.user_id) &&
      !isOwner(member, server) &&
      effectivePermissions(member, server).includes(permission) &&
      !effectivePermissions(member, after).includes(permission),
  ).length;
}

/**
 * How many members the switch would leave without any channel (GEL-103):
 * when it turns `view_channels` off on a custom role or "Alle Mitglieder"
 * (`BASE_ROLE`), the members other than the owner and administrators who
 * hold the flag now but not after.
 */
export function sightLosses(
  server: FlagServer & Pick<ServerDetail, "members">,
  target: string,
  permission: Permission,
): number {
  const current = flagsOf(server, target);
  if (permission !== "view_channels" || !current.includes(permission)) return 0;
  const after = withFlags(
    server,
    target,
    togglePermission(current, permission),
  );
  return server.members.filter(
    (member) =>
      effectivePermissions(member, server).includes(permission) &&
      !effectivePermissions(member, after).includes(permission),
  ).length;
}

/**
 * Whether the switch turns `manage_server` off on a role the actor holds
 * (every member holds "Alle Mitglieder"), so it asks first. Where that would
 * take the actor's last `manage_server`, `switchLock` already refuses it.
 */
export function ownManageOff(
  actor: Person,
  server: FlagServer,
  target: string,
  permission: Permission,
): boolean {
  return (
    permission === "manage_server" &&
    !isOwner(actor, server) &&
    flagsOf(server, target).includes(permission) &&
    (target === BASE_ROLE || actor.role_ids.includes(target))
  );
}

/** Why the actor may not delete the role; `null` when they may. */
export function deleteLock(
  actor: Person,
  role: Pick<ServerRole, "id" | "position">,
  server: FlagServer,
): RoleLock | null {
  if (!outranksRole(actor, role, server)) return "lockedRank";
  const after = {
    ...server,
    roles: server.roles.filter((r) => r.id !== role.id),
  };
  return losesManageServer(actor, server, after) ? "ownManageServer" : null;
}

/** Why the actor may not give the role to anyone: it is not ranked below
 * them (`lockedRank`), or it carries a flag they lack (`notHeld`); `null`
 * when they may. */
export function addLock(
  actor: Person,
  role: Pick<ServerRole, "position" | "permissions">,
  server: FlagServer,
): RoleLock | null {
  if (!outranksRole(actor, role, server)) return "lockedRank";
  const mine = new Set(effectivePermissions(actor, server));
  return role.permissions.every((p) => mine.has(p)) ? null : "notHeld";
}

/** The roles the actor may put on an invite link (GEL-127), in order: with
 * `manage_server` those they may give someone, but never an administrator
 * role. */
export function linkRoles(actor: Person, server: FlagServer): ServerRole[] {
  if (!effectivePermissions(actor, server).includes("manage_server")) return [];
  return rolesInOrder(server).filter(
    (role) =>
      !role.permissions.includes("administrator") &&
      addLock(actor, role, server) === null,
  );
}

/** Why the actor may not duplicate the role (GEL-323): those of giving it to
 * someone, since the copy carries its flags; and a copy of an administrator
 * role is a new one, which only the owner makes (GEL-319). */
export function duplicateLock(
  actor: Person,
  role: Pick<ServerRole, "position" | "permissions">,
  server: FlagServer,
): RoleLock | null {
  const lock = addLock(actor, role, server);
  if (lock) return lock;
  return role.permissions.includes("administrator") && !isOwner(actor, server)
    ? "ownerOnly"
    : null;
}

/** Why the actor may not take the role from the member: it is not ranked
 * below them (`lockedRank`), or it would take their own `manage_server`
 * (`ownManageServer`); `null` when they may. */
export function removeLock(
  actor: Person,
  role: Pick<ServerRole, "id" | "position">,
  member: Pick<Member, "user_id">,
  server: FlagServer,
): RoleLock | null {
  if (!outranksRole(actor, role, server)) return "lockedRank";
  if (member.user_id !== actor.user_id) return null;
  const actorAfter = {
    ...actor,
    role_ids: actor.role_ids.filter((id) => id !== role.id),
  };
  return losesManageServer(actor, server, server, actorAfter)
    ? "ownManageServer"
    : null;
}

/** One row of a member's role picker. */
export type PickerRole = { role: ServerRole; held: boolean; locked: boolean };

/**
 * The roles a member's picker lists, in order: those the actor may assign
 * (`addLock`) and those the member holds, `locked` where the actor may not
 * take them away (`removeLock`).
 */
export function pickerRoles(
  actor: Person,
  member: Person,
  server: FlagServer,
): PickerRole[] {
  const held = new Set(member.role_ids);
  return rolesInOrder(server).flatMap((role): PickerRole[] => {
    if (!held.has(role.id))
      return addLock(actor, role, server)
        ? []
        : [{ role, held: false, locked: false }];
    const locked = removeLock(actor, role, member, server) !== null;
    return [{ role, held: true, locked }];
  });
}

/** From this many rows on, the role picker has a search field. */
export const ROLE_SEARCH_FROM = 8;

/** Members added to or taken from a role in one request, at most. */
export const ROLE_MEMBERS_MAX = 50;

/** A text as a search compares it: lower case, without accents. */
function folded(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Whether a search finds the name: the query, trimmed, anywhere in it,
 * ignoring case and accents. An empty query finds everything. */
export function matchesQuery(name: string, query: string): boolean {
  return folded(name).includes(folded(query.trim()));
}

/** From this many custom roles on, the role editor has a filter field
 * (GEL-323). */
export const ROLE_FILTER_FROM = 10;

/** Who holds the role, in the order of the member list. The owner holds
 * no custom role. */
export function roleHolders(
  role: Pick<ServerRole, "id">,
  server: Pick<ServerDetail, "owner_id" | "members">,
): Member[] {
  return server.members.filter(
    (member) => !isOwner(member, server) && member.role_ids.includes(role.id),
  );
}

/** Whom "Mitglieder hinzufügen" offers: the members who do not hold the
 * role, never the owner, whose name the search finds. */
export function roleCandidates(
  role: Pick<ServerRole, "id">,
  server: Pick<ServerDetail, "owner_id" | "members">,
  query: string,
): Member[] {
  return server.members.filter(
    (member) =>
      !isOwner(member, server) &&
      !member.role_ids.includes(role.id) &&
      matchesQuery(member.name, query),
  );
}
