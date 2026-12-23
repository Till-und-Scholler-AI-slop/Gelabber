// The twelve role colours (v0.10, #516; GEL-323) are fixed tokens on :root, the same in
// every theme, so the dots and swatches of servers/roles.ts always resolve.
// A name takes its role's colour only where the theme reads it at 4.5:1
// (GEL-321); else it keeps the text colour and the role shows as a dot.
/* global URL */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import {
  chatPalette,
  contrast,
  contrastFloors,
  derivedColors,
  ROLE_HEX,
  themeVariables,
} from "./theme/model.ts";
import { BUILTIN_THEMES } from "./theme/presets.ts";

const css = readFileSync(new URL("./index.css", import.meta.url), "utf8");

describe("role colour tokens", () => {
  it("defines --lr-role-* for each of the twelve colours", () => {
    const palette = {
      amber: "#e0a04a",
      blue: "#6fb3d9",
      green: "#85d69b",
      pink: "#d98fb8",
      violet: "#b29ae6",
      coral: "#e08f6f",
      red: "#ef8a8a",
      yellow: "#d9c95a",
      lime: "#a8d65e",
      teal: "#5ccdb8",
      indigo: "#8f9cf2",
      fuchsia: "#d77fe0",
    };
    for (const [color, hex] of Object.entries(palette)) {
      expect(css).toContain(`--lr-role-${color}: ${hex};`);
    }
    expect(ROLE_HEX).toEqual(palette);
  });

  it.each(BUILTIN_THEMES.map((theme) => [theme.id, theme]))(
    "colours names in %s only where they read, else shows the dot",
    (_, theme) => {
      const c = chatPalette(theme).colors;
      const surfaces = [
        c.background,
        c.panel,
        c.surface,
        derivedColors(theme).hover,
      ];
      const vars = themeVariables(theme);
      // 4.5:1, in a high-contrast theme 7:1.
      const ratio = contrastFloors(theme).text;
      for (const [color, hex] of Object.entries(ROLE_HEX)) {
        const name = vars[`--lr-role-${color}-name`];
        const dot = vars[`--lr-role-${color}-dot`];
        const reads = surfaces.every((bg) => contrast(hex, bg) >= ratio);
        expect([name, dot]).toEqual(
          reads ? [hex, "initial"] : ["initial", "inline-block"],
        );
      }
    },
  );

  it("keeps names in their own colour on the light presets", () => {
    const light = themeVariables(
      BUILTIN_THEMES.find((theme) => theme.id === "light"),
    );
    for (const color of Object.keys(ROLE_HEX)) {
      expect(light[`--lr-role-${color}-name`]).toBe("initial");
      expect(light[`--lr-role-${color}-dot`]).toBe("inline-block");
    }
  });

  it("colours names on the dark preset", () => {
    const dark = themeVariables(
      BUILTIN_THEMES.find((theme) => theme.id === "dark"),
    );
    for (const [color, hex] of Object.entries(ROLE_HEX)) {
      expect(dark[`--lr-role-${color}-name`]).toBe(hex);
      expect(dark[`--lr-role-${color}-dot`]).toBe("initial");
    }
  });

  it("checks a custom theme's own surfaces", () => {
    const dark = BUILTIN_THEMES.find((theme) => theme.id === "dark");
    // A mid-grey panel: the pale colours no longer read on it.
    const custom = {
      ...dark,
      id: "custom-00000000-0000-4000-8000-000000000000",
      colors: { ...dark.colors, panel: "#8a8a8a" },
    };
    const vars = themeVariables(custom);
    expect(vars["--lr-role-blue-name"]).toBe("initial");
    expect(vars["--lr-role-blue-dot"]).toBe("inline-block");
  });
});
