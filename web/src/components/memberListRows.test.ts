import { describe, expect, it } from "vitest";

import { compareNames } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import { LIST_SIZES } from "../interface/density.ts";
import type { ServerRole } from "../servers/types.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import {
  groupMembers,
  memberListRows,
  memberRowEstimate,
  membersByName,
  type MemberGroup,
} from "./memberListRows.ts";

const member = (user_id: string, name = user_id, role_ids: string[] = []) => ({
  user_id,
  name,
  role_ids,
  bot: false,
});
const role = (id: string, position: number, hoist: boolean): ServerRole => ({
  id,
  server_id: "s",
  name: id,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at: "2026-01-01T00:00:00Z",
});
const group = (
  key: string,
  ...ids: string[]
): MemberGroup<{ user_id: string }> => ({
  key,
  label: key,
  members: ids.map((user_id) => ({
    member: { user_id },
    presence: key === "x" ? "x" : "o",
  })),
});
const shape = (groups: MemberGroup<{ name: string }>[]) =>
  groups.map((g) => [g.label, g.members.map((m) => m.member.name)]);

const status =
  (map: Record<string, PresenceStatus>) =>
  (id: string): PresenceStatus =>
    map[id] ?? "x";

describe("member groups", () => {
  it("groups members by presence", () => {
    const groups = groupMembers(
      [member("b", "Bob"), member("a", "Ada"), member("c", "Cy")],
      status({ a: "o", b: "i" }),
      { roles: [] },
    );
    expect(groups.map((g) => g.key)).toEqual(["o", "i", "x"]);
    expect(shape(groups)).toEqual([
      ["Online", ["Ada"]],
      ["Abwesend", ["Bob"]],
      ["Offline", ["Cy"]],
    ]);
  });

  it("lists bots apart, whatever role they hold, before who is offline (GEL-292)", () => {
    const groups = groupMembers(
      [
        member("a", "Ada"),
        { ...member("w", "Wetter", ["mods"]), bot: true },
        member("c", "Cy"),
      ],
      status({ a: "o" }),
      { roles: [role("mods", 0, true)] },
    );
    expect(shape(groups)).toEqual([
      ["Online", ["Ada"]],
      ["Bots", ["Wetter"]],
      ["Offline", ["Cy"]],
    ]);
    // Not dimmed like someone offline.
    expect(groups[1]!.members[0]!.presence).toBe("o");
  });

  it("lists do not disturb with the online members (#590)", () => {
    const groups = groupMembers(
      [member("a", "Ada"), member("b", "Bob")],
      status({ a: "d", b: "o" }),
      { roles: [] },
    );
    expect(shape(groups)).toEqual([["Online", ["Ada", "Bob"]]]);
  });

  it("lists online members under their highest role shown apart, by rank (GEL-321)", () => {
    const roles = [
      role("Stammgäste", 2, true),
      role("Moderation", 1, true),
      role("Leitung", 0, false),
    ];
    const groups = groupMembers(
      [
        member("ada", "Ada", ["Leitung", "Moderation", "Stammgäste"]),
        member("bob", "Bob", ["Stammgäste"]),
        member("cy", "Cy", ["Leitung"]),
        member("dee", "Dee", ["Moderation"]),
        member("eve", "Eve"),
      ],
      status({ ada: "o", bob: "i", cy: "o", eve: "o" }),
      { roles },
    );
    expect(groups.map((g) => g.key)).toEqual([
      "role:Moderation",
      "role:Stammgäste",
      "o",
      "x",
    ]);
    expect(shape(groups)).toEqual([
      // Ada's highest role, "Leitung", is not shown apart.
      ["Moderation", ["Ada"]],
      ["Stammgäste", ["Bob"]],
      ["Online", ["Cy", "Eve"]],
      // Offline members stay in Offline, whatever their roles.
      ["Offline", ["Dee"]],
    ]);
    // A role's group keeps each member's own presence.
    expect(groups[1]?.members[0]?.presence).toBe("i");
  });

  it("names the presence groups in the interface's language", () => {
    setLocale("en", { persist: false });
    try {
      const groups = groupMembers([member("u1", "Ada")], () => "i", {
        roles: [],
      });
      expect(groups[0]?.label).toBe("Away");
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("leaves a role shown apart out while none of its members is online", () => {
    const groups = groupMembers(
      [member("ada", "Ada", ["Moderation"])],
      status({}),
      { roles: [role("Moderation", 0, true)] },
    );
    expect(groups.map((g) => g.key)).toEqual(["x"]);
  });
});

describe("members by name", () => {
  /** Numbers in [0, 1) that are the same in every run. */
  function randomFrom(seed: number): () => number {
    let state = seed;
    return () => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return state / 2 ** 32;
    };
  }

  it("sorts once what sorting each group would, on random rosters", () => {
    // Few names, so that many are equal or equal but for case and accents.
    const names = ["Ada", "ada", "Äda", "Ádá", "Zoë", "zoe", "Bob 2", "Bob 10"];
    const statuses = ["o", "i", "d", "x"] as const;
    const roles = [
      role("lead", 0, true),
      role("quiet", 1, false),
      role("mods", 2, true),
    ];
    for (let seed = 1; seed <= 200; seed++) {
      const random = randomFrom(seed);
      const pick = <T>(from: readonly T[]) =>
        from[Math.floor(random() * from.length)]!;
      const members = Array.from({ length: pick([0, 1, 5, 60]) }, (_, n) => ({
        ...member(
          `u${n}`,
          pick(names),
          roles.filter(() => random() < 0.3).map(({ id }) => id),
        ),
        bot: random() < 0.1,
        nickname: random() < 0.3 ? pick(names) : null,
      }));
      const presence = Object.fromEntries(
        members.map(({ user_id }) => [user_id, pick(statuses)]),
      );
      const nameOf = (m: (typeof members)[number]) => m.nickname ?? m.name;

      const expected = groupMembers(members, status(presence), { roles });
      for (const { members: listed } of expected)
        listed.sort((a, b) => compareNames(nameOf(a.member), nameOf(b.member)));

      expect(
        groupMembers(membersByName(members, nameOf), status(presence), {
          roles,
        }),
      ).toEqual(expected);
    }
  });

  it("keeps the given order of equal names, and the list it was given", () => {
    const given = [member("c", "Bob"), member("a", "Bob"), member("b", "Ada")];
    const ids = (members: { user_id: string }[]) =>
      members.map(({ user_id }) => user_id);
    expect(ids(membersByName(given, ({ name }) => name))).toEqual([
      "b",
      "c",
      "a",
    ]);
    expect(ids(given)).toEqual(["c", "a", "b"]);
  });
});

describe("member list rows", () => {
  it("puts each group's heading before its members", () => {
    const rows = memberListRows([group("o", "a", "b"), group("x", "c")]);
    expect(
      rows.map((row) => (row.kind === "heading" ? row.label : row.key)),
    ).toEqual(["o", "a", "b", "x", "c"]);
    expect(rows[0]).toMatchObject({ kind: "heading", count: 2, first: true });
    expect(rows[3]).toMatchObject({ kind: "heading", count: 1, first: false });
    expect(rows[4]).toMatchObject({
      kind: "member",
      presence: "x",
      position: 3,
    });
    // Positions count members across groups, headings left out.
    expect(
      rows.flatMap((row) => (row.kind === "member" ? [row.position] : [])),
    ).toEqual([1, 2, 3]);
  });

  it("keys rows apart from each other, headings from members", () => {
    const rows = memberListRows([
      group("role:o", "x"),
      group("o", "o"),
      group("i", "i"),
    ]);
    const keys = rows.map((row) => row.key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("is empty without members", () => {
    expect(memberListRows([])).toEqual([]);
  });

  it("guesses the first heading without the gap above it", () => {
    const [first, , second] = memberListRows([
      group("o", "a"),
      group("x", "b"),
    ]);
    const { comfortable } = LIST_SIZES;
    expect(memberRowEstimate(first, comfortable)).toBeLessThan(
      memberRowEstimate(second, comfortable),
    );
    expect(memberRowEstimate(undefined, comfortable)).toBe(0);
  });
});
