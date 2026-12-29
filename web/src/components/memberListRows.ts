// The member list as one flat run of rows (#613): each group's heading,
// then its members. A virtual list mounts only the rows in view, so a
// server with thousands of members online keeps a few dozen in the page.

import type { ListSizes } from "../interface/density.ts";
import { translate } from "../i18n/catalog.ts";
import { members as membersCatalog } from "../i18n/catalogs/members.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { compareNames } from "../i18n/format.ts";
import { groupRole, rolesInOrder } from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { presenceGroup, type PresenceGroup } from "../ws/live.ts";

/** A member as the list shows them: with their presence, which a role's
 * group does not tell. */
export type Listed<T> = { member: T; presence: PresenceGroup };

export type MemberGroup<T> = {
  /** `role:<id>` for a role shown apart, `bots`, else the presence group. */
  key: string;
  label: string;
  members: Listed<T>[];
};

type Groupable = Pick<Member, "user_id" | "role_ids" | "bot">;

/** Members by the name the list shows (`nameOf`, GEL-91). */
export function membersByName<T>(
  members: readonly T[],
  nameOf: (member: T) => string,
): T[] {
  return members
    .map((member) => ({ member, name: nameOf(member) }))
    .sort((a, b) => compareNames(a.name, b.name))
    .map(({ member }) => member);
}

/**
 * The member list's groups (GEL-321): first the roles shown apart, by
 * rank, each with the online and idle members whose highest such role it
 * is; then Online, Abwesend, Bots (GEL-292: they have no presence and are
 * listed under no role) and Offline with everyone else. Do not disturb
 * (#590) counts as online. A group keeps the order of `members`, which
 * `membersByName` sorts; empty groups are left out.
 */
export function groupMembers<T extends Groupable>(
  members: readonly T[],
  statusOf: (userId: string) => PresenceStatus,
  server: Pick<ServerDetail, "roles">,
): MemberGroup<T>[] {
  const byRole = new Map<string, Listed<T>[]>();
  const byPresence: Record<PresenceGroup, Listed<T>[]> = {
    o: [],
    i: [],
    x: [],
  };
  const bots: Listed<T>[] = [];
  for (const member of members) {
    if (member.bot) {
      bots.push({ member, presence: "o" });
      continue;
    }
    const presence = presenceGroup(statusOf(member.user_id));
    const role = presence === "x" ? null : groupRole(member, server);
    const listed = { member, presence };
    if (!role) byPresence[presence].push(listed);
    else if (byRole.has(role.id)) byRole.get(role.id)!.push(listed);
    else byRole.set(role.id, [listed]);
  }
  const presenceRows = (group: PresenceGroup) => ({
    key: group,
    label: translate(shell, `presence.${group}`),
    members: byPresence[group],
  });
  const groups: MemberGroup<T>[] = [
    ...rolesInOrder(server).map((role) => ({
      key: `role:${role.id}`,
      label: role.name,
      members: byRole.get(role.id) ?? [],
    })),
    presenceRows("o"),
    presenceRows("i"),
    {
      key: "bots",
      label: translate(membersCatalog, "bot.group"),
      members: bots,
    },
    presenceRows("x"),
  ];
  return groups.filter((group) => group.members.length > 0);
}

export type MemberListRow<T> =
  | {
      kind: "heading";
      key: string;
      label: string;
      count: number;
      /** The list's first row: no gap above it. */
      first: boolean;
    }
  | {
      kind: "member";
      key: string;
      presence: PresenceGroup;
      member: T;
      /** 1-based among the members, headings not counted: what a screen
       * reader announces as "3 of 1000". */
      position: number;
    };

export function memberListRows<T extends { user_id: string }>(
  groups: readonly MemberGroup<T>[],
): MemberListRow<T>[] {
  const rows: MemberListRow<T>[] = [];
  let position = 0;
  for (const { key, label, members } of groups) {
    rows.push({
      kind: "heading",
      key: `group:${key}`,
      label,
      count: members.length,
      first: rows.length === 0,
    });
    for (const { member, presence } of members)
      rows.push({
        kind: "member",
        key: member.user_id,
        presence,
        member,
        position: ++position,
      });
  }
  return rows;
}

/** Height guesses before a row is measured: the heading with the gap above
 * it, a member with a name only. Rows with a status or a voice channel are
 * taller and measured once mounted. */
export function memberRowEstimate(
  row: MemberListRow<unknown> | undefined,
  sizes: ListSizes,
): number {
  if (!row) return 0;
  if (row.kind === "heading") return (row.first ? 8 : sizes.groupGap) + 23;
  return sizes.member + sizes.rowGap;
}
