// The nickname rules the server holds too (GEL-313): trimmed, 1 to 32
// characters counted as code points, no control characters.
import { describe, expect, it } from "vitest";

import { displayName } from "./displayName.ts";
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
