// GEL-335: the card in the accent colour, readable in every theme.
import { describe, expect, it } from "vitest";

import type { NamePaint } from "../people/nameStyle.ts";
import {
  contrast,
  derivedColors,
  mix,
  ROLE_HEX,
  type ThemeDefinition,
} from "../theme/model.ts";
import { BUILTIN_THEMES, builtinTheme } from "../theme/presets.ts";
import type { PaletteColor } from "../servers/types.ts";
import { cardFrame, profileEffect, tintedCard } from "./cardStyle.ts";

const PLAIN: NamePaint = { kind: "plain" };
const ACCENTS = [
  "#000000",
  "#ffffff",
  "#ff0000",
  "#00ff00",
  "#0000ff",
  "#ffee00",
  "#7c6cf2",
  "#808080",
];

describe("a card in the accent colour", () => {
  it("keeps every text at 4.5:1 in every preset theme, whoever's name it shows", () => {
    for (const theme of BUILTIN_THEMES) {
      const { muted, accentText, roleNames } = derivedColors(theme);
      for (const accent of ACCENTS)
        for (const color of Object.keys(ROLE_HEX) as PaletteColor[]) {
          const tint = tintedCard(theme, accent, { kind: "own", color });
          if (!tint) continue;
          for (const ink of [theme.colors.text, muted, accentText])
            expect(contrast(ink, tint.background)).toBeGreaterThanOrEqual(4.5);
          const name = roleNames[color];
          if (name)
            expect(contrast(name, tint.background)).toBeGreaterThanOrEqual(4.5);
        }
    }
  });

  it("mixes in a fifth of the accent colour where the text allows it, never more", () => {
    const dark = BUILTIN_THEMES.find((theme) => theme.mode === "dark")!;
    const { panel, border } = dark.colors;
    expect(tintedCard(dark, "#000000", PLAIN)?.background).toBe(
      mix(panel, "#000000", 0.2),
    );
    const white = tintedCard(dark, "#ffffff", PLAIN)!;
    expect(contrast(white.background, panel)).toBeLessThan(
      contrast(mix(panel, "#ffffff", 0.2), panel),
    );
    expect(white.border).not.toBe(border);
  });

  // The values card_style.rs expects of the desktop app.
  it.each([
    ["dark", "#ffffff", "#3d3f40", "#808384"],
    ["dark", "#ff5500", "#4a2b1a", "#803f1e"],
    ["light", "#ffffff", "#f6f3ed", "#eae6e0"],
    ["rose-pine", "#7c6cf2", "#e2dbe3", "#b7aee3"],
  ])("has the desktop app's colours: %s, %s", (id, accent, background, border) => {
    const theme = BUILTIN_THEMES.find((preset) => preset.id === id)!;
    expect(tintedCard(theme, accent, PLAIN)).toEqual({ background, border });
  });

  it("leaves a high-contrast theme its own colours", () => {
    for (const id of ["high-contrast-light", "high-contrast-dark"])
      for (const accent of ACCENTS)
        expect(tintedCard(builtinTheme(id), accent, PLAIN)).toBeNull();
  });

  it("leaves a theme its own colours whose text barely reads, and a card without an accent colour", () => {
    const own: ThemeDefinition = {
      ...BUILTIN_THEMES[0]!,
      id: "custom-faint",
      mode: "dark",
      colors: {
        ...BUILTIN_THEMES[0]!.colors,
        background: "#202020",
        panel: "#202020",
        surface: "#202020",
        text: "#7f7f7f",
      },
    };
    expect(tintedCard(own, "#ffffff", PLAIN)).toBeNull();
    expect(tintedCard(BUILTIN_THEMES[0]!, null, PLAIN)).toBeNull();
    expect(tintedCard(BUILTIN_THEMES[0]!, "red;", PLAIN)).toBeNull();
    expect(tintedCard(null, "#ffffff", PLAIN)).toBeNull();
  });

  it("reads an effect or a frame of a newer server as none", () => {
    expect(profileEffect("stars")).toBe("stars");
    expect(profileEffect("fireworks")).toBeNull();
    expect(cardFrame("double")).toBe("double");
    expect(cardFrame("toString")).toBeNull();
  });
});
