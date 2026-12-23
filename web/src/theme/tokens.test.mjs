// The desktop app (desktop/ui/src/theme.rs) derives the same tokens from a
// theme's colours by hand. Both sides check themselves against
// tokens.fixture.json, so neither can drift from the other unnoticed (#561).
//
// After a deliberate change to model.ts or the presets:
//   UPDATE_THEME_TOKENS=1 npx vitest run src/theme/tokens.test.mjs
// and the Rust test (theme::tests::tokens_match_the_web) then tells whether
// theme.rs follows.
/* global process, URL */
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { themesCss } from "../public/themes.ts";
import {
  fadeTheme,
  SATURATIONS,
  sidebarPalette,
  themeVariables,
} from "./model.ts";
import { BUILTIN_THEMES } from "./presets.ts";

const FIXTURE = fileURLToPath(
  new URL("./tokens.fixture.json", import.meta.url),
);

/** The tokens both clients compute: hex colours and px radii. */
function picked(theme, saturation) {
  return Object.fromEntries(
    Object.entries(themeVariables(theme, saturation))
      .filter(
        ([name, value]) =>
          name.startsWith("--lr-") &&
          (/^#[0-9a-f]{6}$/i.test(value) || /^\d+(\.\d+)?px$/.test(value)),
      )
      .map(([name, value]) => [name, value.toLowerCase()])
      .sort(([a], [b]) => a.localeCompare(b)),
  );
}

/** What a device draws of `theme` at one step of "Colour saturation". */
function drawn(theme, saturation) {
  const faded = fadeTheme(theme, saturation);
  const sidebars = sidebarPalette(faded);
  return {
    tokens: picked(faded, saturation),
    // Drawn in the sidebars, by a theme with its own colours there.
    ...(sidebars && {
      sidebars: { mode: sidebars.mode, tokens: picked(sidebars, saturation) },
    }),
  };
}

/** The theme whose faded tokens the fixture holds too: its page and its
 * sidebars are the light and the dark palette. */
const FADED = "light-dark-sidebars";

function tokens() {
  return Object.fromEntries(
    BUILTIN_THEMES.map((theme) => [
      theme.id,
      {
        mode: theme.mode,
        style: theme.style,
        colors: theme.colors,
        ...drawn(theme, "100"),
        ...(theme.id === FADED && {
          faded: Object.fromEntries(
            SATURATIONS.filter(({ key }) => key !== "100").map(({ key }) => [
              key,
              drawn(theme, key),
            ]),
          ),
        }),
      },
    ]),
  );
}

describe("theme tokens shared with the desktop app", () => {
  it("match tokens.fixture.json", () => {
    const now = tokens();
    if (process.env.UPDATE_THEME_TOKENS) {
      writeFileSync(FIXTURE, `${JSON.stringify(now, null, 2)}\n`);
    }
    const fixture = JSON.parse(readFileSync(FIXTURE, "utf8"));
    expect(now).toEqual(fixture);
  });

  it("match the field tokens the public pages get", () => {
    // The public pages load without the theme runtime; their stylesheet of
    // themes (public/themes.ts) starts with the dark preset for `:root`.
    const root = themesCss().match(/^:root\{([^}]*)\}/)?.[1] ?? "";
    const copied = Object.fromEntries(
      [...root.matchAll(/(--lr-field-[\w-]+):([^;]+)/g)].map(
        ([, name, value]) => [name, value.trim().toLowerCase()],
      ),
    );
    const dark = JSON.parse(readFileSync(FIXTURE, "utf8")).dark.tokens;
    const expected = Object.fromEntries(
      Object.entries(dark).filter(([name]) => name.startsWith("--lr-field-")),
    );
    expect(Object.keys(expected).length).toBeGreaterThan(0);
    expect(copied).toEqual(expected);
  });
});
