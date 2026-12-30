import { describe, expect, it } from "vitest";

import { supportText, WEB_LICENCES, webPlatform } from "./about.ts";

// Only the names: nothing of them is loaded.
const served = Object.keys(import.meta.glob("../../public/**/*.txt"));

describe("about this app", () => {
  it("names the platform from the user agent", () => {
    for (const [agent, platform] of [
      ["Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Web · Windows"],
      ["Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0", "Web · Linux"],
      [
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1",
        "Web · iOS",
      ],
      ["curl/8", "Web"],
    ])
      expect(webPlatform(agent, "Web"), agent).toBe(platform);
  });

  // GEL-269: the account's id goes along.
  it("writes what support asks for, one fact a line", () => {
    expect(
      supportText("0.15.0", "Web · Windows", { label: "Konto-ID", id: "u1" }),
    ).toBe("Gelabber 0.15.0\nWeb · Windows\nKonto-ID: u1");
  });

  it("every licence text it links is in the image", () => {
    expect(WEB_LICENCES.length).toBeGreaterThan(0);
    for (const { href } of WEB_LICENCES)
      expect(served).toContain(`../../public${href}`);
  });
});
