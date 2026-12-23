import { afterEach, describe, expect, it, vi } from "vitest";

import {
  fadeTheme,
  themeVariables,
  toHsl,
  type ThemeDocument,
} from "./model.ts";
import { accentShown } from "./serverAccent.ts";
import {
  chooseTheme,
  ownThemeId,
  setDeviceTheme,
  useDeviceTheme,
} from "./device.ts";
import { builtinTheme, themeShown } from "./presets.ts";
import {
  THEME_STORAGE_KEY,
  applyDefinition,
  asThemePreference,
  loadThemePreference,
  resolveTheme,
  saveThemePreference,
  sidebarCss,
  type ThemePreference,
} from "./theme.ts";

function memoryStorage(initial?: string) {
  const values = new Map<string, string>();
  if (initial !== undefined) values.set(THEME_STORAGE_KEY, initial);
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  };
}

describe("theme preference", () => {
  it("opens the Living Room in dark mode before a preference is saved", () => {
    expect(asThemePreference("sepia")).toBe("dark");
    expect(loadThemePreference(memoryStorage())).toBe("dark");
    expect(loadThemePreference(memoryStorage("invalid"))).toBe("dark");
  });

  it.each<ThemePreference>(["light", "dark", "system"])(
    "persists and restores %s",
    (preference) => {
      const storage = memoryStorage();
      saveThemePreference(preference, storage);
      expect(loadThemePreference(storage)).toBe(preference);
    },
  );

  it("resolves system mode and ignores system changes for explicit modes", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });
});

describe("applied theme", () => {
  afterEach(() => vi.unstubAllGlobals());

  function page() {
    const properties = new Map<string, string>();
    const meta = new Map<string, string>([["content", "#17191a"]]);
    vi.stubGlobal("document", {
      documentElement: {
        classList: { toggle: vi.fn() },
        dataset: {} as Record<string, string>,
        style: {
          colorScheme: "",
          setProperty: (name: string, value: string) =>
            properties.set(name, value),
        },
      },
      querySelector: (selector: string) =>
        selector === 'meta[name="theme-color"]'
          ? {
              setAttribute: (name: string, value: string) =>
                meta.set(name, value),
            }
          : null,
    });
    return { properties, meta };
  }

  it.each(["light", "dark", "catppuccin-latte", "nord"])(
    "paints the browser chrome in the %s page colour",
    (id) => {
      const { properties, meta } = page();
      const theme = builtinTheme(id);
      applyDefinition(theme);
      expect(meta.get("content")).toBe(theme.colors.background);
      expect(meta.get("content")).toBe(properties.get("--lr-bg"));
    },
  );

  it("follows a custom theme and tolerates a page without the meta tag", () => {
    const { meta } = page();
    const custom = {
      ...builtinTheme("dark"),
      id: "custom-1",
      colors: { ...builtinTheme("dark").colors, background: "#102030" },
    };
    applyDefinition(custom);
    expect(meta.get("content")).toBe("#102030");
    vi.stubGlobal("document", {
      ...document,
      querySelector: () => null,
    });
    expect(() => applyDefinition(custom)).not.toThrow();
  });

  it("shows and remembers a theme at the device's saturation", () => {
    const { properties, meta } = page();
    const stored = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      setItem: (key: string, value: string) => stored.set(key, value),
    });
    const [light, dark] = [builtinTheme("rose-pine"), builtinTheme("nord")];
    applyDefinition(dark, { light, dark }, { saturation: "0" });
    for (const name of ["--lr-accent", "--lr-online", "--lr-role-blue"])
      expect(toHsl(properties.get(name)!).s, name).toBe(0);
    // The next first paint takes the cached colours as they are.
    const cache = JSON.parse(stored.get("gelabber.theme.paint")!);
    expect(cache).toEqual({
      theme: fadeTheme(dark, "0"),
      system: { light: fadeTheme(light, "0"), dark: fadeTheme(dark, "0") },
      saturation: "0",
    });
    expect(cache.theme.colors.background).toBe(meta.get("content"));

    applyDefinition(dark);
    expect(properties.get("--lr-accent")).toBe(dark.colors.accent);
    expect(properties.get("--lr-role-blue")).toBe("#6fb3d9");
  });

  it("draws a server's accent over the theme, and remembers the theme (GEL-232)", () => {
    const { properties } = page();
    const stored = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      setItem: (key: string, value: string) => stored.set(key, value),
    });
    const own = builtinTheme("nord");
    applyDefinition(own, false, { accent: "#3aa89f" });
    const changed = Object.entries(themeVariables(own))
      .filter(([name, value]) => properties.get(name) !== value)
      .map(([name]) => name);
    expect(properties.get("--lr-accent")).toBe("#3aa89f");
    // What follows the accent, and no surface or text.
    expect(changed.sort()).toEqual([
      "--lr-accent",
      "--lr-accent-text",
      "--lr-field-border-focus",
      "--lr-focus",
      "--lr-selected",
    ]);
    const paint: unknown = JSON.parse(stored.get("gelabber.theme.paint")!);
    expect(paint).toEqual({ theme: own, system: false, saturation: "100" });
    // It fades with the rest at the device's saturation (GEL-248).
    applyDefinition(own, false, { accent: "#3aa89f", saturation: "0" });
    expect(toHsl(properties.get("--lr-accent")!).s).toBe(0);
    applyDefinition(own);
    expect(properties.get("--lr-accent")).toBe(own.colors.accent);
  });

  it("shows no server's accent once switched off, nor over a theme tried on", () => {
    const on = { useServerAccents: true };
    expect(accentShown(on, "#3aa89f", false)).toBe("#3aa89f");
    expect(accentShown(on, "#3aa89f", true)).toBeNull();
    expect(accentShown({ useServerAccents: false }, "#3aa89f", false)).toBe(
      null,
    );
  });

  it("keeps the sidebar colours of a theme to the sidebars", () => {
    // The stylesheet API is a browser's; here only what goes into it counts.
    expect(sidebarCss(builtinTheme("light"))).toBe("");
    const theme = builtinTheme("light-dark-sidebars");
    const [inside, apart] = sidebarCss(theme).split("\n");
    expect(inside).toContain(".channel-sidebar");
    expect(inside).toContain(`--lr-text:${theme.colors.sidebarText}`);
    // A dialog or menu opened from a sidebar reads like any other.
    expect(apart).toContain("dialog");
    expect(apart).toContain(".shell-menu");
    expect(apart).toContain(`--lr-text:${theme.colors.text}`);
  });
});

describe("the theme this device shows", () => {
  afterEach(() => setDeviceTheme(null));
  const doc: ThemeDocument = {
    version: 2,
    revision: 1,
    active: "system",
    system: { light: "rose-pine", dark: "nord" },
    useServerAccents: true,
    customThemes: [],
  };

  it("follows the device with the chosen pair", () => {
    expect(themeShown("system", doc, false).id).toBe("rose-pine");
    expect(themeShown("system", doc, true).id).toBe("nord");
    expect(themeShown("gruvbox", doc, false).id).toBe("gruvbox");
  });

  it("prefers the device's own theme until it is switched off", async () => {
    const own = () => ownThemeId(doc, useDeviceTheme.getState().id);
    expect(own()).toBeNull();
    setDeviceTheme("system");
    expect(own()).toBe("system");
    expect(await chooseTheme("gruvbox", doc)).toBe(true);
    expect(own()).toBe("gruvbox");
    setDeviceTheme(null);
    expect(own()).toBeNull();
  });

  it("follows the account when the device's theme was deleted", () => {
    setDeviceTheme("custom-00000000-0000-4000-8000-000000000000");
    expect(ownThemeId(doc, useDeviceTheme.getState().id)).toBeNull();
  });
});
