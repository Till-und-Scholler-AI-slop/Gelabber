import { describe, it, expect } from "vitest";
import { BUILTIN_THEMES, builtinTheme } from "./presets.ts";
import {
  COLOR_KEYS,
  contrast,
  contrastIssues,
  derivedColors,
  fixContrast,
  importTheme,
  isTheme,
  parseThemeDocument,
  randomColors,
  sidebarPalette,
  chatPalette,
  themeVariables,
  toHsl,
  withSidebarColors,
} from "./model.ts";
const parse = (v: unknown) => parseThemeDocument(v, BUILTIN_THEMES);
const sidebars = builtinTheme("light-dark-sidebars");

describe("theme catalogue and files", () => {
  it("ships twelve adapted Omarchy palettes plus three of its own", () => {
    expect(BUILTIN_THEMES).toHaveLength(15);
    for (const theme of BUILTIN_THEMES) {
      expect(contrastIssues(theme), theme.name).toEqual([]);
      const variables = themeVariables(theme);
      expect(
        contrast(variables["--lr-accent-ink"], theme.colors.accent),
      ).toBeGreaterThanOrEqual(4.5);
      expect(importTheme(JSON.stringify(theme))).toMatchObject({
        name: theme.name,
        colors: theme.colors,
      });
    }
  });
  it("imports an independent copy and rejects executable/unknown/versioned data", () => {
    const exported = JSON.stringify(builtinTheme("nord"));
    expect(importTheme(exported).id).not.toBe(importTheme(exported).id);
    for (const invalid of [
      "[]",
      "{",
      JSON.stringify({ ...builtinTheme("nord"), version: 3 }),
      JSON.stringify({ ...builtinTheme("nord"), css: "body{}" }),
      JSON.stringify({
        ...builtinTheme("nord"),
        colors: {
          ...builtinTheme("nord").colors,
          background: "url(https://x)",
        },
      }),
      " ".repeat(65537),
    ])
      expect(() => importTheme(invalid)).toThrow();
  });
  it.each(["clear", "soft", "terminal"])(
    "rejects a %s style array in imports and cached documents",
    (style) => {
      const theme = importTheme(JSON.stringify(builtinTheme("nord")));
      const invalid = { ...theme, style: [style] };
      expect(() => importTheme(JSON.stringify(invalid))).toThrow();
      expect(
        parse({
          version: 1,
          revision: 1,
          active: theme.id,
          customThemes: [invalid],
        }),
      ).toBeNull();
    },
  );
  it.each(COLOR_KEYS)(
    "rejects a %s colour array in imports and cached documents",
    (key) => {
      const theme = importTheme(JSON.stringify(builtinTheme("nord")));
      const invalid = {
        ...theme,
        colors: { ...theme.colors, [key]: [theme.colors[key]] },
      };
      expect(() => importTheme(JSON.stringify(invalid))).toThrow();
      expect(
        parse({
          version: 1,
          revision: 1,
          active: theme.id,
          customThemes: [invalid],
        }),
      ).toBeNull();
    },
  );
  it("validates references, unique custom IDs, names and limits", () => {
    const theme = importTheme(JSON.stringify(BUILTIN_THEMES[0]));
    const doc = {
      version: 1,
      revision: 1,
      active: theme.id,
      customThemes: [theme],
    };
    expect(parse(doc)).toMatchObject({ active: theme.id });
    for (const invalid of [
      { ...doc, active: "missing" },
      { ...doc, revision: -1 },
      { ...doc, customThemes: [theme, theme] },
      { ...doc, customThemes: [{ ...theme, id: "dark" }] },
      { ...doc, customThemes: [{ ...theme, name: "x".repeat(61) }] },
    ])
      expect(parse(invalid)).toBeNull();
  });
  it("reads a version 1 document with the default pair", () => {
    const old = {
      version: 1,
      revision: 3,
      active: "system",
      customThemes: [],
    };
    expect(parse(old)).toEqual({
      ...old,
      version: 2,
      system: { light: "light", dark: "dark" },
    });
    expect(parse({ ...old, system: { light: "light", dark: "dark" } })).toBe(
      null,
    );
  });
  it("takes any theme of the matching mode for System, and no other", () => {
    const custom = importTheme(JSON.stringify(sidebars));
    const doc = {
      version: 2,
      revision: 1,
      active: "system",
      system: { light: custom.id, dark: "nord" },
      customThemes: [custom],
    };
    expect(parse(doc)?.system).toEqual({ light: custom.id, dark: "nord" });
    for (const system of [
      undefined,
      { light: "nord", dark: "dark" },
      { light: "light", dark: "rose-pine" },
      { light: "light", dark: "missing" },
      { light: "system", dark: "dark" },
      { light: "light" },
    ])
      expect(parse({ ...doc, system }), JSON.stringify(system)).toBeNull();
  });
  it("takes sidebar colours in version 2 only, and only as a pair", () => {
    const half = { ...sidebars.colors, sidebarMuted: undefined };
    expect(importTheme(JSON.stringify(sidebars)).colors).toEqual(
      sidebars.colors,
    );
    for (const invalid of [
      { ...sidebars, version: 1 },
      { ...sidebars, colors: half },
    ])
      expect(() => importTheme(JSON.stringify(invalid))).toThrow();
  });
  it("repairs low contrast while keeping editable colours scoped", () => {
    const original = BUILTIN_THEMES[0];
    const broken = {
      ...original,
      colors: {
        ...original.colors,
        text: original.colors.background,
        muted: original.colors.background,
        // Mid grey: neither dark nor light ink reaches 4.5:1 on it.
        accent: "#7a7a7a",
      },
    };
    expect(contrastIssues(broken)).toHaveLength(3);
    expect(contrastIssues(fixContrast(broken))).toEqual([]);
    expect(broken.colors.text).toBe(original.colors.background);
  });
});

describe("own text colours for the sidebars", () => {
  const paint = (colors: Partial<Record<string, string>>) =>
    ({
      ...sidebars,
      colors: { ...sidebars.colors, ...colors },
    }) as typeof sidebars;

  it("checks sidebar text on the sidebars only", () => {
    // White reads on the dark sidebars; on the light page it would not.
    expect(contrastIssues(paint({ sidebarText: "#ffffff" }))).toEqual([]);
    const issues = contrastIssues(
      paint({
        sidebarText: sidebars.colors.panel,
        sidebarMuted: sidebars.colors.panel,
      }),
    );
    expect(issues).toHaveLength(2);
  });

  it("checks page text on the page only", () => {
    expect(contrast(sidebars.colors.text, sidebars.colors.panel)).toBeLessThan(
      4.5,
    );
    expect(contrastIssues(sidebars)).toEqual([]);
    expect(
      contrastIssues(paint({ text: sidebars.colors.background })),
    ).toHaveLength(1);
  });

  it("repairs either side without touching the other", () => {
    const fixed = fixContrast(paint({ sidebarText: sidebars.colors.panel }));
    expect(contrastIssues(fixed)).toEqual([]);
    expect(fixed.colors.text).toBe(sidebars.colors.text);
  });

  it("draws nothing outside the sidebars in their colours", () => {
    const { background, surface } = sidebars.colors;
    const page = chatPalette(sidebars).colors;
    for (const color of [page.panel, page.rail]) {
      expect(contrast(color, background)).toBeLessThan(1.3);
      expect(contrast(color, surface)).toBeLessThan(1.3);
    }
    expect(sidebarPalette(sidebars)).toMatchObject({
      mode: "dark",
      colors: {
        panel: sidebars.colors.panel,
        rail: sidebars.colors.rail,
        text: sidebars.colors.sidebarText,
      },
    });
    expect(sidebarPalette(builtinTheme("light"))).toBeNull();
  });

  it("switches on with readable colours and off without a trace", () => {
    const light = builtinTheme("light");
    const on = withSidebarColors(light, true);
    expect(on.colors.sidebarText).toBeDefined();
    expect(contrastIssues(on)).toEqual([]);
    // A theme without them is one that older clients read.
    expect(withSidebarColors(on, false)).toEqual(light);
  });
});

describe("random colours", () => {
  // A seeded generator (mulberry32): a failure names the seed to repeat.
  const seeded = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };

  it("always pass the contrast check, in either mode", () => {
    for (const id of ["dark", "light", "light-dark-sidebars"])
      for (let seed = 0; seed < 500; seed++) {
        const theme = randomColors(builtinTheme(id), seeded(seed));
        expect(isTheme(theme), `${id}, seed ${seed}`).toBe(true);
        expect(contrastIssues(theme), `${id}, seed ${seed}`).toEqual([]);
      }
  });

  it("change all eight colours and nothing else", () => {
    const theme = { ...builtinTheme("nord"), name: "Mein Abend" };
    const { colors, ...rest } = randomColors(theme, seeded(1));
    const { colors: before, ...kept } = theme;
    expect(rest).toEqual(kept);
    expect(Object.keys(colors)).toEqual([...COLOR_KEYS]);
    for (const key of COLOR_KEYS) expect(colors[key]).not.toBe(before[key]);
  });
});

describe("derived interface colours", () => {
  const surfaces = (theme: (typeof BUILTIN_THEMES)[number]) => {
    const d = derivedColors(theme);
    return { c: chatPalette(theme).colors, d };
  };

  it.each(
    [...BUILTIN_THEMES, { ...sidebarPalette(sidebars)!, name: "Sidebars" }].map(
      (theme) => [theme.name, theme] as const,
    ),
  )("%s meets the contrast targets of every role", (_, theme) => {
    const { c, d } = surfaces(theme);
    const atLeast = (fg: string, bgs: string[], ratio: number) => {
      for (const bg of bgs)
        expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(
          ratio,
        );
    };
    atLeast(d.accentInk, [c.accent], 4.5);
    atLeast(d.accentText, [c.background, c.panel, c.surface, d.selected], 4.5);
    atLeast(d.borderStrong, [c.background, c.panel, c.surface, d.elevated], 3);
    atLeast(d.onlineText, [c.panel, c.surface], 4.5);
    atLeast(d.muted, [c.panel, c.surface, d.hover], 4.5);
    atLeast(
      d.subtle,
      [c.background, c.panel, c.surface, d.elevated, d.hover],
      4.5,
    );
    atLeast(d.danger, [c.background, c.panel, c.surface], 4.5);
    atLeast("#ffffff", [d.dangerBg], 4.5);
    atLeast(d.onLive, [d.live], 4.5);
    atLeast(d.live, [c.background, c.panel, c.surface], 3);
    atLeast(d.liveText, [c.background, c.panel, c.surface], 4.5);
    for (const tile of d.tiles) atLeast(c.text, [tile], 4.5);
    for (const [, hex] of d.code) atLeast(hex, [c.panel], 4.5);
  });

  it("keeps the colours of code the same in every built-in theme of a mode", () => {
    for (const mode of ["dark", "light"] as const) {
      const all = BUILTIN_THEMES.filter((theme) => theme.mode === mode);
      expect(
        new Set(all.map((theme) => JSON.stringify(derivedColors(theme).code)))
          .size,
      ).toBe(1);
    }
  });

  it("keeps code readable on a custom theme's panel", () => {
    const panel = "#8a7f76";
    const theme = {
      ...BUILTIN_THEMES[0],
      colors: { ...BUILTIN_THEMES[0].colors, panel },
    };
    for (const [kind, hex] of derivedColors(theme).code)
      expect(contrast(hex, panel), kind).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps Live apart from danger and the accent", () => {
    // Hue distance on the colour wheel, in degrees.
    const apart = (a: string, b: string) => {
      const d = Math.abs(toHsl(a).h - toHsl(b).h) % 360;
      return Math.min(d, 360 - d);
    };
    for (const theme of BUILTIN_THEMES) {
      const d = derivedColors(theme);
      expect(d.live, theme.id).not.toBe(d.dangerBg);
      // Dark ink on the coral, white on the danger red: never the same pair.
      expect(d.onLive, theme.id).toBe("#111111");
      if (toHsl(theme.colors.accent).s >= 0.3)
        expect(apart(d.live, theme.colors.accent), theme.id).toBeGreaterThan(
          15,
        );
    }
    expect(themeVariables(BUILTIN_THEMES[0])["--lr-live"]).toBe("#ff7b5c");
    expect(themeVariables(BUILTIN_THEMES[1])["--lr-live"]).toBe("#db5b24");
    // Ristretto's accent is a salmon: Live turns pinker, past it.
    const ristretto = BUILTIN_THEMES.find((t) => t.id === "ristretto")!;
    const r = derivedColors(ristretto);
    // The same values as the native theme's test.
    expect([r.live, r.onLive, r.liveText]).toEqual([
      "#ff5c74",
      "#111111",
      "#ff667c",
    ]);
  });

  it("derives a readable Live for custom themes", () => {
    // A light theme on a coral-ish surface: the fill gives way to keep its
    // ink, the text colour still reads.
    const odd = {
      ...BUILTIN_THEMES[1],
      colors: {
        ...BUILTIN_THEMES[1].colors,
        background: "#f08a70",
        panel: "#f29a84",
        surface: "#e9806a",
      },
    };
    const d = derivedColors(odd);
    expect(contrast(d.onLive, d.live)).toBeGreaterThanOrEqual(4.5);
    for (const bg of [
      odd.colors.background,
      odd.colors.panel,
      odd.colors.surface,
    ])
      expect(contrast(d.liveText, bg)).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps the accent fill as designed, light amber included", () => {
    const light = BUILTIN_THEMES.find((theme) => theme.id === "light")!;
    expect(light.colors.accent).toBe("#e8a638");
    const variables = themeVariables(light);
    expect(variables["--lr-accent"]).toBe("#e8a638");
    expect(variables["--lr-accent-text"]).not.toBe("#e8a638");
    expect(variables["--lr-focus"]).toBe(variables["--lr-accent-text"]);
    for (const theme of BUILTIN_THEMES)
      expect(fixContrast(theme).colors.accent).toBe(theme.colors.accent);
  });

  it("emits one radius scale per style and maps Tailwind onto it", () => {
    const radius = (style: "clear" | "soft" | "terminal") =>
      themeVariables({ ...BUILTIN_THEMES[0], style });
    expect(radius("clear")["--lr-radius-md"]).toBe("7px");
    expect(radius("soft")["--lr-radius-xl"]).toBe("20px");
    expect(radius("terminal")["--lr-radius-lg"]).toBe("2px");
    expect(radius("clear")["--radius-2xl"]).toBe("var(--lr-radius-xl)");
    expect(radius("clear")["--radius-xl"]).toBe("var(--lr-radius-md)");
    expect(radius("clear")["--radius-lg"]).toBe("var(--lr-radius-sm)");
  });

  it("gives every tile token and the backdrop per mode", () => {
    const dark = themeVariables(BUILTIN_THEMES[0]);
    const light = themeVariables(BUILTIN_THEMES[1]);
    for (let i = 1; i <= 8; i++) {
      expect(dark[`--lr-tile-${i}`]).toMatch(/^#[\da-f]{6}$/);
      expect(light[`--lr-tile-${i}`]).toMatch(/^#[\da-f]{6}$/);
    }
    expect(dark["--lr-backdrop"]).not.toBe(light["--lr-backdrop"]);
  });
});
