// GEL-311: a group without a name shows up to three of its other members
// and "+n"; one with a name shows it.
import { describe, expect, it } from "vitest";

import { conversationName, groupName } from "./group.ts";
import type { Group } from "./types.ts";

const member = (name: string) => ({
  id: `u-${name}`,
  name,
  avatar_url: null,
  joined_at: "2026-12-20T00:00:00Z",
});
const group = (names: string[], name?: string): Group => ({
  id: "g1",
  kind: "group",
  callable: true,
  created_at: "2026-12-20T00:00:00Z",
  members: names.map(member),
  ...(name === undefined ? {} : { name }),
});

describe("a group's name", () => {
  it("is its own name when it has one", () => {
    expect(
      groupName(group(["Lena", "Anna", "Ben"], "Wanderfreunde"), "u-Lena"),
    ).toBe("Wanderfreunde");
  });

  it("is the other members without the viewer, up to three, then +n", () => {
    expect(groupName(group(["Lena", "Anna", "Ben"]), "u-Lena")).toBe(
      "Anna, Ben",
    );
    expect(
      groupName(
        group(["Anna", "Lena", "Ben", "Cem", "Dana", "Emil"]),
        "u-Lena",
      ),
    ).toBe("Anna, Ben, Cem +2");
  });

  it("uses the viewer's nicknames and says when a member was deleted", () => {
    const deleted = { ...member("Ben"), name: "", deleted: true };
    const withDeleted: Group = {
      ...group(["Lena", "Anna"]),
      members: [...group(["Lena", "Anna"]).members, deleted],
    };
    expect(
      groupName(withDeleted, "u-Lena", new Map([["u-Anna", "Anni"]])),
    ).toBe("Anni, Gelöschtes Konto");
  });

  it("is a DM's peer for a DM", () => {
    expect(
      conversationName(
        {
          id: "d1",
          kind: "dm",
          callable: true,
          created_at: "2026-12-20T00:00:00Z",
          peer: { id: "u-Anna", name: "Anna", avatar_url: null },
        },
        "u-Lena",
      ),
    ).toBe("Anna");
  });
});
