import { describe, it, expect } from "vitest";
import { BUILTIN_THEMES, builtinTheme } from "./presets.ts";
import {
  canSave,
  COLOR_KEYS,
  contrast,
  contrastIssues,
  derivedColors,
  fadeTheme,
  fixContrast,
  importTheme,
  isHighContrast,
  isTheme,
  parseThemeDocument,
  randomColors,
  sidebarPalette,
  chatPalette,
  SATURATIONS,
  themeVariables,
  toHsl,
  withAccent,
  withGradient,
  withSidebarColors,
  type Gradient,
  type GradientKey,
  type Saturation,
  type ThemeDefinition,
} from "./model.ts";
const parse = (v: unknown) => parseThemeDocument(v, BUILTIN_THEMES);
const sidebars = builtinTheme("light-dark-sidebars");

describe("theme catalogue and files", () => {
  it("ships twelve adapted Omarchy palettes plus five of its own", () => {
    expect(BUILTIN_THEMES).toHaveLength(17);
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
      useServerAccents: true,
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
      useServerAccents: true,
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
  it("makes a server's accent readable in every preset", () => {
    for (const theme of BUILTIN_THEMES)
      for (let red = 0; red < 256; red += 15) {
        const hex = red.toString(16).padStart(2, "0");
        const shown = withAccent(theme, `#${hex}7777`);
        const variables = themeVariables(shown);
        const { accent } = shown.colors;
        expect(
          contrast(variables["--lr-accent-ink"], accent),
          `${theme.id} ${hex}`,
        ).toBeGreaterThanOrEqual(4.5);
        expect(
          contrast(variables["--lr-accent-text"], theme.colors.background),
          `${theme.id} ${hex}`,
        ).toBeGreaterThanOrEqual(4.5);
        // What "Improve contrast" makes of the same accent.
        const edited = { ...theme.colors, accent: `#${hex}7777` };
        expect(fixContrast({ ...theme, colors: edited }).colors.accent).toBe(
          accent,
        );
      }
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
  /** Holds `theme`, as drawn at `saturation`, to what every role needs:
   * 4.5:1 for text and 3:1 for borders and fills, unless told otherwise. */
  const meets = (
    theme: ThemeDefinition,
    saturation: Saturation = "100",
    { text, edge } = { text: 4.5, edge: 3 },
  ) => {
    const c = chatPalette(theme).colors,
      d = derivedColors(theme, saturation);
    const atLeast = (fg: string, bgs: string[], ratio: number) => {
      for (const bg of bgs)
        expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(
          ratio,
        );
    };
    const page = [c.background, c.panel, c.surface];
    atLeast(c.text, page, text);
    atLeast(d.accentInk, [c.accent], text);
    atLeast(d.accentText, [...page, d.selected], text);
    atLeast(d.borderStrong, [...page, d.elevated], edge);
    atLeast(d.onlineText, [c.panel, c.surface], text);
    atLeast(d.muted, [c.panel, c.surface, d.hover], text);
    atLeast(d.subtle, [...page, d.elevated, d.hover], text);
    atLeast(d.danger, page, text);
    atLeast("#ffffff", [d.dangerBg], text);
    atLeast(d.onLive, [d.live], text);
    atLeast(d.live, page, edge);
    atLeast(d.liveText, page, text);
    atLeast(d.online, page, edge);
    atLeast(d.warning, page, edge);
    for (const tile of d.tiles) atLeast(c.text, [tile], text);
    for (const [, hex] of d.code) atLeast(hex, [c.panel], text);
    for (const hex of Object.values(d.roleNames))
      if (hex) atLeast(hex, [...page, d.hover], text);
  };

  it.each(BUILTIN_THEMES.map((theme) => [theme.name, theme] as const))(
    "%s meets the contrast targets of every role at every saturation",
    (_, theme) => {
      for (const { key } of SATURATIONS) {
        const faded = fadeTheme(theme, key);
        meets(faded, key);
        const beside = sidebarPalette(faded);
        if (beside) meets(beside, key);
      }
    },
  );

  it.each(BUILTIN_THEMES.map((theme) => [theme.name, theme] as const))(
    "%s: what floats has an edge of its own, a band that shows and text that reads",
    (_, theme) => {
      const high = isHighContrast(theme);
      for (const { key } of SATURATIONS) {
        const of = themeVariables(fadeTheme(theme, key), key);
        const float = of["--lr-float"],
          band = of["--lr-float-band"],
          edge = of["--lr-float-edge"];
        expect(contrast(band, float)).toBeGreaterThanOrEqual(1.12);
        expect(contrast(edge, float)).toBeGreaterThanOrEqual(high ? 4.5 : 1.7);
        expect(contrast(edge, float)).toBeGreaterThanOrEqual(
          contrast(of["--lr-border"], float),
        );
        for (const name of [
          "--lr-text",
          "--lr-float-muted",
          "--lr-float-subtle",
          "--lr-float-accent-text",
          "--lr-float-danger",
          "--lr-float-online-text",
          "--lr-float-warning",
        ])
          for (const on of [float, band])
            expect(
              contrast(of[name], on),
              `${name} on ${on}`,
            ).toBeGreaterThanOrEqual(high ? 7 : 4.5);
      }
    },
  );

  it.each(["high-contrast-light", "high-contrast-dark"])(
    "%s has text at 7:1 and borders at 4.5:1 on every surface",
    (id) => {
      for (const { key } of SATURATIONS) {
        const theme = fadeTheme(builtinTheme(id), key);
        meets(theme, key, { text: 7, edge: 4.5 });
        const c = theme.colors,
          d = derivedColors(theme, key);
        for (const area of [
          c.background,
          c.panel,
          c.surface,
          c.rail,
          d.elevated,
          d.hover,
          d.selected,
        ]) {
          expect(contrast(c.text, area)).toBeGreaterThanOrEqual(7);
          expect(contrast(d.muted, area)).toBeGreaterThanOrEqual(7);
          expect(contrast(c.border, area)).toBeGreaterThanOrEqual(4.5);
        }
        // Short warnings are text.
        for (const area of [c.background, c.panel, c.surface])
          expect(contrast(d.warning, area)).toBeGreaterThanOrEqual(7);
      }
    },
  );

  it("tells a high-contrast theme by its colours, a copy included", () => {
    expect(BUILTIN_THEMES.filter(isHighContrast).map((t) => t.id)).toEqual([
      "high-contrast-light",
      "high-contrast-dark",
    ]);
    const copy = importTheme(
      JSON.stringify(builtinTheme("high-contrast-dark")),
    );
    expect(isHighContrast(copy)).toBe(true);
    // A saturated border would lose its contrast with the colour.
    const blue = { ...copy, colors: { ...copy.colors, border: "#7f7fff" } };
    expect(isHighContrast(blue)).toBe(true);
    for (const { key } of SATURATIONS)
      expect(isHighContrast(fadeTheme(blue, key)), key).toBe(true);
  });

  it("fades every colour, down to greys", () => {
    const colors = (id: string, saturation: Saturation) =>
      Object.entries(
        themeVariables(fadeTheme(builtinTheme(id), saturation), saturation),
      ).flatMap(([name, value]) => {
        const hex = value.match(/^#[\da-f]{6}$/i)?.[0];
        const rgb = value
          .match(/rgb\((\d+) (\d+) (\d+)/)
          ?.slice(1)
          .map(Number);
        const channels =
          rgb ??
          (hex && [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)));
        return channels
          ? [[name, Math.max(...channels) - Math.min(...channels)] as const]
          : [];
      });
    for (const id of ["dark", "light", "catppuccin", "rose-pine"]) {
      const full = new Map(colors(id, "100"));
      expect(full.get("--lr-role-violet")).toBeGreaterThan(0);
      expect(full.get("--lr-live")).toBeGreaterThan(0);
      for (const [name, chroma] of colors(id, "0"))
        expect(chroma, `${id} ${name}`).toBe(0);
      const half = new Map(colors(id, "50"));
      for (const name of ["--lr-accent", "--lr-live", "--lr-role-violet"])
        expect(half.get(name), `${id} ${name}`).toBeLessThan(full.get(name)!);
    }
    // A saturation of 100 % changes nothing.
    expect(fadeTheme(sidebars, "100")).toEqual(sidebars);
  });

  it("keeps the colours of code the same in every built-in theme of a mode", () => {
    for (const mode of ["dark", "light"] as const) {
      // The high-contrast themes keep it at 7:1 instead.
      const all = BUILTIN_THEMES.filter(
        (theme) => theme.mode === mode && !isHighContrast(theme),
      );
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
      // Dark ink on the dark coral of the light high-contrast theme would
      // not reach 7:1.
      if (theme.id !== "high-contrast-light")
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

describe("gradients", () => {
  const flat = importTheme(JSON.stringify(builtinTheme("nord")));
  const paint = (
    key: GradientKey,
    to: string,
    theme: ThemeDefinition = flat,
    angle: Gradient["angle"] = 90,
  ) => withGradient(theme, key, { to, angle });

  it("travels in a theme file of version 2, with a colour and a fixed angle", () => {
    const theme = paint("background", "#3b4252");
    const text = JSON.stringify(theme);
    expect(theme.version).toBe(2);
    expect(importTheme(text)).toEqual({ ...theme, id: expect.any(String) });
    for (const invalid of [
      { ...theme, version: 1 },
      { ...theme, gradients: {} },
      { ...theme, gradients: { rail: { to: "#3b4252", angle: 90 } } },
      { ...theme, gradients: { accent: { to: "red", angle: 90 } } },
      { ...theme, gradients: { accent: { to: "#3b4252", angle: 60 } } },
      { ...theme, gradients: { accent: { to: "#3b4252" } } },
      { ...theme, gradients: { accent: { to: "#3b4252", angle: 0, x: 1 } } },
    ])
      expect(() => importTheme(JSON.stringify(invalid))).toThrow();
    // Taken off again, it is the theme it was.
    expect(withGradient(theme, "background", null)).toEqual(flat);
  });

  it("checks text on both ends and in the middle", () => {
    const issues = (theme: ThemeDefinition) => contrastIssues(theme).length;
    expect(issues(flat)).toBe(0);
    expect(issues(paint("background", "#3b4252"))).toBe(0);
    for (const key of ["background", "sidebar", "accent"] as const)
      expect(
        issues(paint(key, key === "accent" ? "#1a1a1a" : "#eceff4")),
        key,
      ).toBeGreaterThan(0);
    // Dark grey reads on both ends; between them the page is darker.
    const light = builtinTheme("light");
    const between = paint("background", "#00c8c8", {
      ...light,
      colors: {
        ...light.colors,
        background: "#ff8080",
        text: "#383838",
        muted: "#111111",
      },
    });
    for (const end of ["#ff8080", "#00c8c8"])
      expect(contrast("#383838", end)).toBeGreaterThanOrEqual(4.5);
    expect(contrastIssues(between)).toEqual([
      "Text ist auf mindestens einer Fläche schwer lesbar.",
    ]);
  });

  it("checks a sidebar's gradient against the sidebar's own text", () => {
    const to = (color: string) =>
      contrastIssues(paint("sidebar", color, sidebars));
    expect(to("#2c3032")).toEqual([]);
    expect(to("#ffffff")).toContain(
      "Text in den Seitenleisten ist schwer lesbar.",
    );
  });

  it("saves only what can be read, and Improve contrast makes it so", () => {
    for (const theme of [
      paint("background", "#ffffff"),
      paint("sidebar", "#ffffff"),
      paint("accent", "#101010"),
      paint("sidebar", "#ffffff", paint("background", "#ffffff")),
      paint("sidebar", "#ffffff", sidebars),
      // No ink reads on this accent, so it moves too.
      paint("accent", "#303030", {
        ...flat,
        colors: { ...flat.colors, accent: "#7a7a7a" },
      }),
    ]) {
      expect(canSave(theme)).toBe(false);
      const fixed = fixContrast(theme);
      expect(contrastIssues(fixed)).toEqual([]);
      expect(canSave(fixed)).toBe(true);
      expect(fixed.gradients).not.toEqual(theme.gradients);
      for (const [key, { to }] of Object.entries(fixed.gradients!))
        expect(to, key).not.toBe(
          theme.colors[key === "sidebar" ? "panel" : (key as "accent")],
        );
    }
    // A flat theme is only warned about.
    const pale = { ...flat, colors: { ...flat.colors, text: "#444444" } };
    expect(contrastIssues(pale)).not.toEqual([]);
    expect(canSave(pale)).toBe(true);
  });

  it("leaves a readable gradient alone", () => {
    const theme = paint("background", "#3b4252");
    expect(fixContrast(theme)).toEqual(theme);
  });

  it("becomes CSS where it is drawn, and none anywhere else", () => {
    const variables = themeVariables(paint("sidebar", "#3b4252", flat, 135));
    expect(variables).toMatchObject({
      "--lr-panel-image": `linear-gradient(135deg, ${flat.colors.panel}, #3b4252) border-box`,
      "--lr-bg-image": "initial",
      "--lr-page": "initial",
      "--lr-accent-image": "initial",
    });
    expect(themeVariables(paint("background", "#3b4252"))["--lr-page"]).toBe(
      "transparent",
    );
  });

  it("stays flat in a high-contrast theme", () => {
    const theme = paint("background", "#ffffff", {
      ...builtinTheme("high-contrast-dark"),
      id: flat.id,
    });
    expect(themeVariables(theme)["--lr-bg-image"]).toBe("initial");
    expect(contrastIssues(theme)).toEqual([]);
  });

  it("belongs to the page or to the sidebars of a theme with two texts", () => {
    const both = paint(
      "sidebar",
      "#2c3032",
      paint("background", "#ffffff", sidebars),
    );
    expect(chatPalette(both).gradients).toEqual({
      background: { to: "#ffffff", angle: 90 },
    });
    expect(sidebarPalette(both)?.gradients).toEqual({
      sidebar: { to: "#2c3032", angle: 90 },
    });
  });

  it("gives way to a server's accent, fades, and is rolled with the rest", () => {
    const theme = paint("accent", "#b48ead", paint("background", "#3b4252"));
    expect(withAccent(theme, "#ff8a5c").gradients).toEqual({
      background: theme.gradients!.background,
    });
    const grey = fadeTheme(theme, "0").gradients!.accent!.to;
    expect(toHsl(grey).s).toBe(0);
    for (let i = 0; i < 50; i++) {
      const rolled = randomColors(theme);
      expect(isTheme(rolled)).toBe(true);
      expect(contrastIssues(rolled)).toEqual([]);
      expect(rolled.gradients!.background!.angle).toBe(90);
      expect(rolled.gradients!.background!.to).not.toBe("#3b4252");
    }
  });
});
