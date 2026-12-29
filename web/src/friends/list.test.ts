// GEL-285: which friends a tab and the search field show, which tab an
// address without one opens, and the friend code a link carries.

import { describe, expect, it } from "vitest";

import { friendLink, parseFriendCode } from "./code.ts";
import { defaultTab, friendsShown } from "./list.ts";
import type { Friend } from "./types.ts";

function friend(
  username: string,
  name: string,
  status?: Friend["status"],
): Friend {
  return {
    user: { id: username, name, username, avatar_url: null },
    since: "2026-01-01T00:00:00.000Z",
    ...(status ? { status } : {}),
  };
}

const lena = friend("lena", "Lena Berg", "o");
const bo = friend("bo.b", "Bo", "i");
const mia = friend("mia", "Mia", "d");
const kai = friend("kai", "Kai Lenz");

const names = (list: Friend[]) => list.map((f) => f.user.username);

describe("the friend list's tabs", () => {
  it("lists online, idle and do-not-disturb friends on Online, everyone on Alle", () => {
    expect(names(friendsShown([lena, bo, mia, kai], "online", ""))).toEqual([
      "lena",
      "bo.b",
      "mia",
    ]);
    expect(names(friendsShown([lena, bo, mia, kai], "all", ""))).toEqual([
      "lena",
      "bo.b",
      "mia",
      "kai",
    ]);
  });

  it("opens Online while anyone is online, Alle otherwise", () => {
    expect(defaultTab([kai, bo])).toBe("online");
    expect(defaultTab([kai])).toBe("all");
    expect(defaultTab([])).toBe("all");
  });
});

describe("searching the friend list", () => {
  it("finds a part of the name or username, in any case", () => {
    const all = [lena, bo, mia, kai];
    expect(names(friendsShown(all, "all", "LEN"))).toEqual(["lena", "kai"]);
    expect(names(friendsShown(all, "all", " @bo. "))).toEqual(["bo.b"]);
    expect(names(friendsShown(all, "all", "berg"))).toEqual(["lena"]);
    expect(names(friendsShown(all, "all", "zoe"))).toEqual([]);
  });

  it("finds an accented name typed without accents, and the other way round", () => {
    const jose = friend("pepe", "José");
    const andre = friend("a.b", "Andre");
    expect(names(friendsShown([jose, andre], "all", "José"))).toEqual(["pepe"]);
    expect(names(friendsShown([jose, andre], "all", "jose"))).toEqual(["pepe"]);
    expect(names(friendsShown([jose, andre], "all", "andré"))).toEqual(["a.b"]);
  });

  it("searches only usernames after an @", () => {
    // "Kai Lenz" holds "len" in his name, not in his username.
    expect(names(friendsShown([lena, kai], "all", "@len"))).toEqual(["lena"]);
  });

  it("searches only the open tab", () => {
    expect(names(friendsShown([lena, kai], "online", "len"))).toEqual(["lena"]);
  });
});

describe("a friend code from a link", () => {
  it("takes the code in any case, with or without its dash", () => {
    for (const raw of ["K7QX-M2PD", "k7qx-m2pd", "k7qxm2pd", " K7QX M2PD "])
      expect(parseFriendCode(raw)).toBe("K7QX-M2PD");
  });

  it("drops what cannot be a code", () => {
    for (const raw of ["", "K7QX-M2P", "K7QX-M2PDX", "K0QX-M2PD", "<b>x</b>"])
      expect(parseFriendCode(raw)).toBeNull();
  });

  it("links to /friend/ with the code as shown", () => {
    expect(friendLink("https://chat.example.org", "K7QX-M2PD")).toBe(
      "https://chat.example.org/friend/K7QX-M2PD",
    );
  });
});
