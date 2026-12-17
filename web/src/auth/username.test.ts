import { describe, expect, it } from "vitest";

import { suggestUsername, validateUsername } from "./username.ts";

describe("usernames (GEL-269)", () => {
  it("suggests one for a display name", () => {
    for (const [name, username] of [
      ["Lena", "lena"],
      ["Lena Müller", "lena.mueller"],
      ["José-María", "jose.maria"],
      ["  Groß  Straße ", "gross.strasse"],
      [".. A . B ..", "a.b"],
      ["李雷", ""],
      ["Max 2005", "max.2005"],
      [`${"a".repeat(31)} b`, "a".repeat(31)],
    ] as const)
      expect(suggestUsername(name), name).toBe(username);
  });

  it("takes what the server takes, with the @ and in capitals too", () => {
    for (const typed of ["lena", " @Lena.M_87 ", "ab", "a".repeat(32)])
      expect(validateUsername(typed), typed).toBeNull();
    for (const [typed, code] of [
      [" @ ", "required"],
      ["a", "too_short"],
      ["a".repeat(33), "too_long"],
      ["le..na", "invalid"],
      ["le na", "invalid"],
      ["@@lena", "invalid"],
      ["lenä", "invalid"],
      ["le-na", "invalid"],
    ] as const)
      expect(validateUsername(typed), typed).toBe(code);
  });
});
