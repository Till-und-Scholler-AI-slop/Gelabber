import { describe, expect, it } from "vitest";

import {
  inviteCodes,
  membersNamed,
  visibleMembers,
  type MemberView,
} from "./memberList.ts";
import type { Member, MemberJoin } from "./types.ts";

const member = (
  user_id: string,
  name: string,
  joined_at: string,
  role_ids: string[] = [],
): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at,
  deactivated: false,
  bot: false,
  role: "member",
  role_ids,
});

const WHOLE_LIST: MemberView = {
  search: "",
  sort: "oldest",
  role: "all",
  invite: null,
};

// In the server's order: join time, then user id.
const MEMBERS = [
  member("u1", "Zoe", "2026-01-01T10:00:00Z", ["r-mod"]),
  member("u2", "adam", "2026-02-01T10:00:00.000002Z"),
  // A microsecond after Adam: only the server's order tells them apart.
  member("u3", "Ärne", "2026-02-01T10:00:00.000003Z", ["r-reg"]),
  member("u4", "Marta", "2026-03-01T10:00:00Z", ["r-reg", "r-mod"]),
  member("u5", "Bernd", "2026-04-01T10:00:00Z"),
];

const JOINS: MemberJoin[] = [
  { user_id: "u1", via: "created", invite_code: null, invited_by: null },
  {
    user_id: "u2",
    via: "invite",
    invite_code: "abc123",
    invited_by: { id: "u1", name: "Zoe" },
  },
  { user_id: "u3", via: "invite", invite_code: "xyz789", invited_by: null },
  { user_id: "u4", via: "invite", invite_code: "abc123", invited_by: null },
  // A member who left since: their code is no longer a choice.
  { user_id: "gone", via: "invite", invite_code: "old000", invited_by: null },
];

const names = (view: Partial<MemberView>, joins = JOINS) =>
  visibleMembers(MEMBERS, joins, { ...WHOLE_LIST, ...view }).map((m) => m.name);

describe("visible members (GEL-166)", () => {
  it("shows everyone oldest first by default, as the server lists them", () => {
    expect(names({})).toEqual(["Zoe", "adam", "Ärne", "Marta", "Bernd"]);
  });

  it("puts the newest first: the server's order turned round", () => {
    expect(names({ sort: "newest" })).toEqual([
      "Bernd",
      "Marta",
      "Ärne",
      "adam",
      "Zoe",
    ]);
  });

  it("sorts names as the interface's language does, not by code point", () => {
    expect(names({ sort: "name" })).toEqual([
      "adam",
      "Ärne",
      "Bernd",
      "Marta",
      "Zoe",
    ]);
  });

  it("breaks a name tie by user id", () => {
    const twins = [
      member("b", "Kim", "2026-01-01T00:00:00Z"),
      member("a", "Kim", "2026-02-01T00:00:00Z"),
    ];
    expect(
      visibleMembers(twins, undefined, { ...WHOLE_LIST, sort: "name" }).map(
        (m) => m.user_id,
      ),
    ).toEqual(["a", "b"]);
  });

  it("finds a name by any part of it, ignoring case and outer spaces", () => {
    expect(names({ search: "  AR " })).toEqual(["Marta"]);
    expect(names({ search: "är" })).toEqual(["Ärne"]);
    expect(names({ search: "e" })).toEqual(["Zoe", "Ärne", "Bernd"]);
    expect(names({ search: "nobody" })).toEqual([]);
  });

  it("keeps the holders of one role, or those without any", () => {
    expect(names({ role: { roleId: "r-reg" } })).toEqual(["Ärne", "Marta"]);
    expect(names({ role: { roleId: "r-mod" } })).toEqual(["Zoe", "Marta"]);
    expect(names({ role: "none" })).toEqual(["adam", "Bernd"]);
  });

  it("keeps who joined with the chosen invite; an unlisted member matches none", () => {
    expect(names({ invite: "abc123" })).toEqual(["adam", "Marta"]);
    expect(names({ invite: "xyz789" })).toEqual(["Ärne"]);
    expect(names({ invite: "abc123" }, [])).toEqual([]);
  });

  it("combines search, role and invite, then sorts", () => {
    expect(
      names({
        search: "a",
        role: { roleId: "r-reg" },
        invite: "abc123",
        sort: "newest",
      }),
    ).toEqual(["Marta"]);
    expect(names({ search: "e", sort: "name" })).toEqual([
      "Ärne",
      "Bernd",
      "Zoe",
    ]);
    expect(names({ search: "e", role: "none", sort: "newest" })).toEqual([
      "Bernd",
    ]);
  });
});

describe("invite codes to filter by", () => {
  it("lists each code a current member joined with once, sorted", () => {
    expect(inviteCodes(MEMBERS, JOINS)).toEqual(["abc123", "xyz789"]);
    expect(inviteCodes(MEMBERS, JOINS.slice(0, 1))).toEqual([]);
  });
});

describe("membersNamed", () => {
  const people = [
    member("u1", "Zoe", ""),
    { ...member("u2", "adam", ""), nickname: "Käpt’n" },
    { ...member("u3", "Mia", ""), username: "mia.k" },
  ];
  const found = (query: string) =>
    membersNamed(people, query, new Map([["u1", "Schwester"]])).map(
      (one) => one.name,
    );

  it("finds people by display name, nickname and username", () => {
    expect(found(" zo ")).toEqual(["Zoe"]);
    expect(found("käpt")).toEqual(["adam"]);
    expect(found("schwester")).toEqual(["Zoe"]);
    expect(found("mia.k")).toEqual(["Mia"]);
    expect(found("@mia")).toEqual(["Mia"]);
    expect(found("niemand")).toEqual([]);
  });

  it("lists everyone by name before anything is typed", () => {
    expect(found("")).toEqual(["adam", "Mia", "Zoe"]);
  });
});
