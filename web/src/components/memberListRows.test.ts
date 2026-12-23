import { describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { LIST_SIZES } from "../interface/density.ts";
import type { ServerRole } from "../servers/types.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import {
  groupMembers,
  memberListRows,
  memberRowEstimate,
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

describe("member groups", () => {
  const status =
    (map: Record<string, PresenceStatus>) =>
    (id: string): PresenceStatus =>
      map[id] ?? "x";

  it("groups members by presence, by name within a group", () => {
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
