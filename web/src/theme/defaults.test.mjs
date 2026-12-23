/* global URL */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import defaults from "./defaults.json";
import { BUILTIN_THEMES } from "./presets.ts";
import { fillThemeColours } from "./themeHtml.ts";

const html = readFileSync(new URL("../../index.html", import.meta.url), "utf8");

describe("default theme colours", () => {
  it("reach index.html only through build-time placeholders", () => {
    for (const mode of ["dark", "light"])
      for (const key of ["background", "text"]) {
        expect(html).toContain(`%theme.${mode}.${key}%`);
        expect(html.toLowerCase()).not.toContain(defaults[mode][key]);
      }
  });

  it("fills every placeholder from defaults.json", () => {
    const filled = fillThemeColours(html);
    expect(filled).not.toMatch(/%theme\./);
    expect(filled).toContain(`content="${defaults.dark.background}"`);
    expect(() => fillThemeColours("%theme.dark.glow%")).toThrow();
  });
});

// The server refuses a theme it does not know, and shows it to older clients
// by its mode.
it("has the presets the server knows, each in its mode", () => {
  const source = readFileSync(
    new URL("../../../backend/api/src/themes.rs", import.meta.url),
    "utf8",
  );
  const list = /const BUILTINS: .*?= &\[(.*?)\];/s.exec(source)[1];
  const known = [...list.matchAll(/\("([^"]+)", Mode::(\w+)\)/g)].map(
    ([, id, mode]) => [id, mode.toLowerCase()],
  );
  expect(BUILTIN_THEMES.map(({ id, mode }) => [id, mode])).toEqual(known);
});
