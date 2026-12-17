// The themes as the public pages get them (themes.ts): the system's light or
// dark without a script, any preset with one, and readable in each.
import { describe, expect, it } from "vitest";

import { contrast } from "../theme/model.ts";
import { BUILTIN_THEMES, builtinTheme } from "../theme/presets.ts";
import { themesCss } from "./themes.ts";

const css = themesCss();

/** The variables of the rule that starts with `selector`. */
function variables(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector}{`);
  expect(start, selector).toBeGreaterThanOrEqual(0);
  const body = css.slice(start + selector.length + 1, css.indexOf("}", start));
  return Object.fromEntries(
    body.split(";").map((line) => {
      const colon = line.indexOf(":");
      return [line.slice(0, colon), line.slice(colon + 1)];
    }),
  );
}

describe("themesCss", () => {
  it("follows the system's light or dark until a theme is picked", () => {
    const dark = variables(":root");
    expect(dark["color-scheme"]).toBe("dark");
    expect(dark["--lr-text"]).toBe(builtinTheme("dark").colors.text);
    const light = variables(
      "@media (prefers-color-scheme:light){:root:not([data-theme])",
    );
    expect(light["color-scheme"]).toBe("light");
    expect(light["--lr-text"]).toBe(builtinTheme("light").colors.text);
  });

  it.each(BUILTIN_THEMES)("$name is readable on the page's ground", (theme) => {
    const of = variables(`[data-theme="${theme.id}"]`);
    for (const ground of ["--page", "--raised"])
      for (const text of ["--lr-text", "--lr-muted", "--lr-accent-text"])
        expect(
          contrast(of[text], of[ground]),
          `${text} on ${ground}`,
        ).toBeGreaterThanOrEqual(4.5);
  });
});
