// Server settings › Mitglieder (GEL-166): which members the list shows and
// in which order. Filters combine; the sort runs over what they keep.

import { compareNames } from "../i18n/format.ts";
import type { Member, MemberJoin } from "./types.ts";

export type MemberSort = "oldest" | "newest" | "name";

/** Every member, those without a custom role, or the holders of one. */
export type RoleFilter = "all" | "none" | { roleId: string };

export type MemberView = {
  search: string;
  sort: MemberSort;
  role: RoleFilter;
  /** Only who joined with this invite code; `null`: everyone. */
  invite: string | null;
  /** The viewer's nicknames, by user id: the search finds them too
   * (GEL-313). */
  nicknames?: ReadonlyMap<string, string>;
};

export const WHOLE_LIST: MemberView = {
  search: "",
  sort: "oldest",
  role: "all",
  invite: null,
};

const byName = (a: Member, b: Member) =>
  compareNames(a.name, b.name) ||
  (a.user_id < b.user_id ? -1 : a.user_id > b.user_id ? 1 : 0);

function holds(member: Member, role: RoleFilter): boolean {
  if (role === "all") return true;
  if (role === "none") return member.role_ids.length === 0;
  return member.role_ids.includes(role.roleId);
}

/** The members the list shows, in the chosen order. `members` comes in the
 * server's order, oldest first: join time to the microsecond, then user id.
 * `joins` only matters for the invite filter: a member it does not list
 * matches no code. */
export function visibleMembers(
  members: readonly Member[],
  joins: readonly MemberJoin[] | undefined,
  { search, sort, role, invite, nicknames }: MemberView,
): Member[] {
  const needle = search.trim().toLocaleLowerCase();
  const invited =
    invite === null
      ? null
      : new Set(
          (joins ?? []).flatMap((join) =>
            join.invite_code === invite ? [join.user_id] : [],
          ),
        );
  const kept = members.filter(
    (member) =>
      [member.name, nicknames?.get(member.user_id) ?? ""].some((name) =>
        name.toLocaleLowerCase().includes(needle),
      ) &&
      holds(member, role) &&
      (invited === null || invited.has(member.user_id)),
  );
  if (sort === "newest") return kept.reverse();
  if (sort === "name") return kept.sort(byName);
  return kept;
}

/** The members whose account name, nickname in the server, username or
 * nickname from the viewer holds `query`, by name: the choice of a new
 * owner. A leading "@" asks for the username. */
export function membersNamed(
  members: readonly Member[],
  query: string,
  nicknames: ReadonlyMap<string, string>,
): Member[] {
  const needle = query.trim().toLocaleLowerCase();
  return members
    .filter((member) =>
      [
        member.name,
        member.nickname,
        nicknames.get(member.user_id),
        `@${member.username}`,
      ].some((name) => name?.toLocaleLowerCase().includes(needle)),
    )
    .sort(byName);
}

/** The invite codes current members joined with, each once, sorted: the
 * choices of the invite filter. */
export function inviteCodes(
  members: readonly Member[],
  joins: readonly MemberJoin[],
): string[] {
  const current = new Set(members.map((member) => member.user_id));
  const codes = new Set(
    joins.flatMap((join) =>
      join.invite_code !== null && current.has(join.user_id)
        ? [join.invite_code]
        : [],
    ),
  );
  return [...codes].sort();
}
