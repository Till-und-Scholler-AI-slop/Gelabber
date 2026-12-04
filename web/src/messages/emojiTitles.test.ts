import { describe, expect, it } from "vitest";

import { shortName } from "./emojiTitles.ts";

describe("emoji names on hover (GEL-177)", () => {
  it("writes a name as a short code", () => {
    expect(shortName("thumbs up")).toBe(":thumbs_up:");
    expect(shortName("flag: Germany")).toBe(":flag_germany:");
    expect(shortName("Gesicht mit Freudentränen")).toBe(
      ":gesicht_mit_freudentränen:",
    );
    expect(shortName("keycap: 1")).toBe(":keycap_1:");
    expect(shortName("thumbs up: medium skin tone")).toBe(
      ":thumbs_up_medium_skin_tone:",
    );
    expect(shortName("")).toBe("");
    expect(shortName("!!!")).toBe("");
  });
});
