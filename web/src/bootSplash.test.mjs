// The static splash in index.html says "Verbinde …" until React's first render
// replaces it. When the entry bundle fails to load or run, it has to say so.
/* global URL */
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { describe, expect, it } from "vitest";

import { translateIn } from "./i18n/catalog.ts";
import { language } from "./i18n/catalogs/language.ts";
import { detectLocale } from "./i18n/locale.ts";
import { APP_ICONS } from "./interface/preferences.ts";
import { builtinTheme } from "./theme/presets.ts";

const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
const offline = readFileSync(
  new URL("../public/offline.html", import.meta.url),
  "utf8",
);
const inline = html.match(/<script>([\s\S]*?)<\/script>/)[1];

/** The picture the shell's own styles give the splash. */
function splashIcon(variant) {
  const picture = (selector) =>
    html.match(
      new RegExp(`${escape(selector)} \\{[^}]*url\\("([^"]+)"\\)`),
    )?.[1];
  return (
    picture(`html[data-app-icon="${variant}"] .boot-splash-icon`) ??
    picture("      .boot-splash-icon")
  );
}

/** Runs the shell's inline script and returns its error listener and the splash. */
function boot({
  stored = null,
  preferences = null,
  systemReduces = false,
  languages = ["de-DE"],
  storage,
} = {}) {
  const listeners = [];
  const splash = { attributes: {} };
  splash.setAttribute = (name, value) => (splash.attributes[name] = value);
  class HTMLScriptElement {}
  class ErrorEvent {}
  const context = {
    HTMLScriptElement,
    ErrorEvent,
    addEventListener: (type, listener, capture) =>
      listeners.push({ type, listener, capture }),
    localStorage: storage ?? {
      getItem: (key) =>
        ({
          "gelabber.locale": stored,
          "gelabber.interface": preferences && JSON.stringify(preferences),
        })[key] ?? null,
    },
    navigator: { languages, language: languages[0] },
    matchMedia: (query) => ({
      matches: query.includes("reduced-motion") ? systemReduces : true,
    }),
    document: {
      documentElement: {
        lang: "de",
        classList: { toggle() {} },
        dataset: {},
        style: { setProperty() {} },
      },
      querySelector: (selector) =>
        selector === ".boot-splash" ? splash : null,
    },
  };
  context.window = context;
  runInNewContext(inline, context);
  const errors = listeners.filter((entry) => entry.type === "error");
  return {
    errors,
    splash,
    HTMLScriptElement,
    ErrorEvent,
    lang: context.document.documentElement.lang,
    reducedMotion: context.document.documentElement.dataset.reducedMotion,
    icon: splashIcon(context.document.documentElement.dataset.appIcon),
  };
}

const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

describe("boot splash", () => {
  it.each(["de", "en"])("has the %s texts from the language catalog", (l) => {
    const text = (key) => escape(translateIn(l, language, key));
    expect(html).toMatch(
      new RegExp(`<span lang="${l}">${text("splash.connecting")}</span>`),
    );
    // A failure text with a reload next to it.
    expect(html).toMatch(
      new RegExp(
        `<span lang="${l}">\\s*${text("splash.failed")}\\s*` +
          `<a href="">${text("splash.reload")}</a>\\s*</span>`,
      ),
    );
  });

  // It appears on its own, away from focus: a screen reader has to hear it.
  it("announces the failure text as an alert", () => {
    expect(html).toMatch(/<p role="alert">\s*<span lang="de">\s*Gelabber/);
  });

  it("shows only the texts of the chosen language", () => {
    expect(html).toContain('html:not([lang="en"]) .boot-splash [lang="en"]');
    expect(html).toContain('html[lang="en"] .boot-splash [lang="de"]');
  });

  it.each([
    [["de-AT"]],
    [["fr-FR", "en-US"]],
    [["fr"]],
    [["en-GB", "de"]],
    [[]],
  ])("picks the language for %j as detectLocale does", (languages) => {
    expect(boot({ languages }).lang).toBe(detectLocale(languages));
  });

  it("prefers the language this device last showed", () => {
    expect(boot({ stored: "en", languages: ["de-DE"] }).lang).toBe("en");
    expect(boot({ stored: "de", languages: ["en-GB"] }).lang).toBe("de");
    expect(boot({ stored: "fr", languages: ["de-DE"] }).lang).toBe("de");
  });

  it("still picks one when the storage is blocked", () => {
    const storage = {
      getItem: () => {
        throw new Error("blocked");
      },
    };
    expect(boot({ storage, languages: ["de-CH"] }).lang).toBe("de");
  });

  // GEL-252: before the first paint, as useReducedMotion decides later.
  it.each([
    [null, "false", "true"],
    [{ uiScale: "large" }, "false", "true"],
    [{ motion: "system" }, "false", "true"],
    [{ motion: "reduce" }, "true", "true"],
    [{ motion: "full" }, "false", "false"],
    // The switch of v0.30 and before.
    [{ reducedMotion: true }, "true", "true"],
    [{ reducedMotion: false }, "false", "true"],
    [{ motion: "full", reducedMotion: true }, "false", "false"],
  ])("with %j stored, reduces motion", (preferences, plays, reduces) => {
    expect(boot({ preferences }).reducedMotion).toBe(plays);
    expect(boot({ preferences, systemReduces: true }).reducedMotion).toBe(
      reduces,
    );
  });

  it("follows the system's motion when the storage is blocked", () => {
    const storage = {
      getItem: () => {
        throw new Error("blocked");
      },
    };
    expect(boot({ storage }).reducedMotion).toBe("false");
    expect(boot({ storage, systemReduces: true }).reducedMotion).toBe("true");
  });

  // GEL-214: before the app runs, the same picture it shows afterwards.
  it.each(Object.entries(APP_ICONS))("shows the %s icon", (appIcon, src) => {
    expect(boot({ preferences: { appIcon } }).icon).toBe(src);
  });

  it("shows the amber icon without a known choice", () => {
    expect(boot().icon).toBe(APP_ICONS.amber);
    expect(boot({ preferences: { appIcon: "winter" } }).icon).toBe(
      APP_ICONS.amber,
    );
    const storage = {
      getItem: () => {
        throw new Error("blocked");
      },
    };
    expect(boot({ storage }).icon).toBe(APP_ICONS.amber);
  });

  it("shows it when the entry script fails to load", () => {
    const { errors, splash, HTMLScriptElement } = boot();
    // Load errors do not bubble: only a capturing listener sees them.
    expect(errors.map((entry) => entry.capture)).toEqual([true]);
    errors[0].listener({ target: new HTMLScriptElement() });
    expect(splash.attributes["data-failed"]).toBe("");
  });

  it("shows it when the entry script throws", () => {
    const { errors, splash, ErrorEvent } = boot();
    errors[0].listener(new ErrorEvent());
    expect(splash.attributes["data-failed"]).toBe("");
  });

  it("ignores an image that fails", () => {
    const { errors, splash } = boot();
    errors[0].listener({ target: {} });
    expect(splash.attributes).toEqual({});
  });
});

/** The page colour the offline page takes from the app's paint cache. */
function offlineColours(cache, systemDark) {
  const colours = {};
  runInNewContext(offline.match(/<script>([\s\S]*?)<\/script>/)[1], {
    localStorage: {
      getItem: (key) =>
        key === "gelabber.theme.paint" ? JSON.stringify(cache) : null,
    },
    navigator: { languages: ["de"] },
    matchMedia: () => ({ matches: systemDark }),
    document: {
      documentElement: {
        style: {
          setProperty: (name, value) => (colours[name] = value),
          set colorScheme(mode) {
            colours.mode = mode;
          },
        },
      },
      querySelector: () => ({ setAttribute() {} }),
    },
  });
  return [colours.mode, colours["--bg"]];
}

describe("offline page", () => {
  const blocks = Object.fromEntries(
    [...offline.matchAll(/<main lang="(\w+)">([\s\S]*?)<\/main>/g)].map(
      ([, l, body]) => [l, body.replace(/\s+/g, " ")],
    ),
  );

  it.each(["de", "en"])("has the %s texts from the language catalog", (l) => {
    const text = (key) => translateIn(l, language, key);
    expect(blocks[l]).toContain(`<h1>${text("offline.heading")}</h1>`);
    expect(blocks[l]).toContain(`<p> ${text("offline.body")} </p>`);
    expect(blocks[l]).toContain(`>${text("offline.retry")}</a>`);
  });

  it("names the page in both languages", () => {
    expect(offline).toContain(
      `<title>${translateIn("de", language, "offline.title")}</title>`,
    );
    expect(offline).toContain(
      `document.title = "${translateIn("en", language, "offline.title")}"`,
    );
  });

  it("picks the language as the shell does", () => {
    const pick = (source) =>
      source.slice(
        source.indexOf("let locale = null;"),
        source.indexOf("document.documentElement.lang = locale;"),
      );
    expect(pick(offline)).toBe(pick(html));
  });

  // GEL-220: the app cached both while it was on, and the device may have
  // changed its mode since.
  it("follows the device with the pair of themes chosen for System", () => {
    const light = builtinTheme("rose-pine");
    const dark = builtinTheme("nord");
    const cache = { theme: light, system: { light, dark } };
    expect(offlineColours(cache, true)).toEqual([
      "dark",
      dark.colors.background,
    ]);
    expect(offlineColours(cache, false)).toEqual([
      "light",
      light.colors.background,
    ]);
    const older = { theme: light, system: true };
    expect(offlineColours(older, true)).toEqual(["dark", "#17191a"]);
    const one = { theme: light, system: false };
    expect(offlineColours(one, true)).toEqual([
      "light",
      light.colors.background,
    ]);
  });
});
