// The nickname rules the server holds too (GEL-313): trimmed, 1 to 32
// characters counted as code points, no control characters.
import { describe, expect, it } from "vitest";

import {
  displayName,
  serverLooks,
  shownPerson,
  type ServerLooks,
} from "./displayName.ts";
import { asNicknames } from "./api.ts";
import { nicknameProblem } from "./nicknames.ts";

describe("nicknameProblem", () => {
  it("counts code points, not UTF-16 units, after trimming", () => {
    expect(nicknameProblem(`  ${"🐝".repeat(32)}  `)).toBeNull();
    expect(nicknameProblem("🐝".repeat(33))).toBe("long");
    expect(nicknameProblem("a".repeat(32))).toBeNull();
  });

  it("turns down an empty name and control characters", () => {
    expect(nicknameProblem("   ")).toBe("empty");
    expect(nicknameProblem("Bea\u0007")).toBe("control");
  });
});

describe("displayName", () => {
  const nicknames = new Map([["u2", "Bienchen"]]);

  it("shows the viewer's nickname over the account's name", () => {
    expect(displayName({ id: "u2", name: "Bea" }, nicknames)).toBe("Bienchen");
    expect(displayName({ id: "u3", name: "Cleo" }, nicknames)).toBe("Cleo");
  });

  it("names a deleted account the same for everyone", () => {
    expect(displayName({ id: "u2", name: "", deleted: true }, nicknames)).toBe(
      "Gelöschtes Konto",
    );
  });
});

describe("shownPerson in a server (GEL-91)", () => {
  const mine = new Map([["u2", "Bienchen"]]);
  const server = serverLooks([
    { user_id: "u2", nickname: "Beatrix", server_avatar_url: null },
    { user_id: "u3", nickname: "Cleopatra", server_avatar_url: null },
    { user_id: "u4", nickname: null, server_avatar_url: null },
  ]);
  const name = (id: string, nicknames = mine, inServer: ServerLooks = server) =>
    shownPerson({ id, name: `account ${id}` }, nicknames, inServer).name;

  it("shows the viewer's nickname, else the server's, else the account's name", () => {
    expect(name("u2")).toBe("Bienchen");
    expect(name("u3")).toBe("Cleopatra");
    expect(name("u4")).toBe("account u4");
  });

  it("shows the picture uploaded for the server, the account's elsewhere (GEL-94)", () => {
    const looks = serverLooks([
      {
        user_id: "u2",
        nickname: null,
        server_avatar_url: "/api/server-avatars/s/u2/f",
      },
      { user_id: "u3", nickname: "Cleopatra", server_avatar_url: null },
    ]);
    const picture = (id: string, inServer: ServerLooks) =>
      shownPerson({ id, name: id, avatar_url: "/a.webp" }, mine, inServer)
        .avatarUrl;
    expect(picture("u2", looks)).toBe("/api/server-avatars/s/u2/f");
    expect(picture("u3", looks)).toBe("/a.webp");
    // Someone who left the server: their messages show the account's.
    expect(picture("gone", looks)).toBe("/a.webp");
    expect(picture("u2", null)).toBe("/a.webp");
  });

  it("applies no server's nickname outside a server", () => {
    expect(name("u3", mine, null)).toBe("account u3");
    expect(name("u2", mine, null)).toBe("Bienchen");
  });

  it("keeps the account's name and picture beside the name shown", () => {
    expect(
      shownPerson(
        { id: "u3", name: "Cleo", avatar_url: "/a.webp" },
        new Map(),
        server,
      ),
    ).toEqual({
      id: "u3",
      name: "Cleopatra",
      accountName: "Cleo",
      avatarUrl: "/a.webp",
    });
  });

  it("names a deleted account the same in a server", () => {
    expect(
      shownPerson({ id: "u3", name: "", deleted: true }, mine, server).name,
    ).toBe("Gelöschtes Konto");
  });
});

describe("asNicknames", () => {
  it("keeps the whole rows and reads anything else as none", () => {
    expect(
      asNicknames([
        { user_id: "u2", nickname: "Bienchen" },
        { user_id: "u3" },
        null,
      ]),
    ).toEqual([{ user_id: "u2", nickname: "Bienchen" }]);
    expect(asNicknames({})).toEqual([]);
    expect(asNicknames(undefined)).toEqual([]);
  });
});
