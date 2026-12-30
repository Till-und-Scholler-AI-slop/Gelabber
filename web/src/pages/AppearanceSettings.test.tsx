import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  chosen: "compact",
  density: "comfortable",
  motion: "system",
  messageDisplay: "cozy",
  /** Null draws the chosen text size. */
  drawn: null as string | null,
  themes: {
    owner: "u1",
    doc: {
      version: 2,
      revision: 1,
      active: "dark",
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: [] as { id: string; name: string }[],
    },
    pending: { kind: "apply", id: "light" } as unknown,
    status: "conflict",
    error:
      "Auf einem anderen Gerät geändert. Deine Änderung bleibt erhalten. Erneut anwenden übernimmt sie auf den aktuellen Stand.",
  },
}));
// The text size chosen and the one drawn, which a narrow window lowers.
vi.mock("../interface/preferences.ts", async (actual) => {
  const module = await actual<typeof import("../interface/preferences.ts")>();
  return {
    ...module,
    useInterfacePreferences: () => ({
      ...module.parsePreferences({
        uiScale: fixture.chosen,
        density: fixture.density,
        motion: fixture.motion,
        messageDisplay: fixture.messageDisplay,
      }),
      patch: vi.fn(),
    }),
  };
});
vi.mock("../interface/drawnScale.ts", () => ({
  useDrawnScale: () => fixture.drawn ?? fixture.chosen,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
vi.mock("../theme/account.ts", () => ({
  changeTheme: vi.fn(),
  retryThemes: vi.fn(),
  syncThemes: vi.fn(),
  useAccountThemes: () => fixture.themes,
}));

import { setLocale } from "../i18n/locale.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";

describe("appearance settings", () => {
  it("offers the retry its theme sync message names", () => {
    // The conflict text says "Erneut anwenden"; this page needs the button.
    const html = renderToStaticMarkup(<AppearanceSettings />);
    expect(html).toContain("Erneut anwenden übernimmt sie");
    expect(html).toMatch(/<button[^>]*>Erneut anwenden<\/button>/);
  });

  it("starts with the language, above the colour scheme", () => {
    const html = renderToStaticMarkup(<AppearanceSettings />);
    expect(html.indexOf("Sprache")).toBeLessThan(html.indexOf("Farbschema"));
    expect(html).toContain('name="ui-language"');
    expect(html).toContain("Nachrichten anderer werden nicht übersetzt.");
  });

  it.each([
    ["de", "Deutsch</span>", "English<small>Englisch</small>"],
    ["en", "Deutsch<small>German</small>", "English</span>"],
  ] as const)(
    "names the other language in %s below its own name",
    (locale, deutsch, english) => {
      setLocale(locale, { persist: false });
      try {
        const html = renderToStaticMarkup(<AppearanceSettings />);
        expect(html).toContain(`<span class="ui-choice__text">${deutsch}`);
        expect(html).toContain(`<span class="ui-choice__text">${english}`);
        expect(html).toMatch(
          new RegExp(
            `name="ui-language" checked=""/><span class="ui-choice__text">${
              locale === "de" ? "Deutsch" : "English"
            }`,
          ),
        );
      } finally {
        setLocale("de", { persist: false });
      }
    },
  );

  it.each([
    ["system", "Dem System folgen", "nach der Einstellung deines Geräts"],
    ["reduce", "Reduzieren", "auch wenn dein Gerät sie erlaubt"],
    ["full", "Nicht reduzieren", "auch wenn dein Gerät sie reduziert"],
  ])("says what the motion choice %s does (GEL-252)", (motion, name, hint) => {
    fixture.motion = motion;
    try {
      const html = renderToStaticMarkup(<AppearanceSettings />);
      expect(html).toContain(`selected="">${name}</option>`);
      expect(html).toMatch(
        new RegExp(`Bewegung reduzieren<small>[^<]*${hint}`),
      );
    } finally {
      fixture.motion = "system";
    }
  });

  it.each([
    ["cozy", "Gemütlich", "Mit Avatar, Name und Zeit über dem Text."],
    ["compact", "Kompakt", "Zeit, Name und Text in einer Zeile, ohne Avatare."],
  ])("says how %s lays out messages (GEL-240)", (display, name, hint) => {
    fixture.messageDisplay = display;
    try {
      const html = renderToStaticMarkup(<AppearanceSettings />);
      expect(html).toContain(`selected="">${name}</option>`);
      expect(html).toContain(`Nachrichtenanzeige<small>${hint}</small>`);
    } finally {
      fixture.messageDisplay = "cozy";
    }
  });

  it("offers the messages' own text sizes (GEL-240)", () => {
    const select = renderToStaticMarkup(<AppearanceSettings />).match(
      /<select[^>]*id="message-text-size"[^>]*>(.*?)<\/select>/,
    );
    expect(select?.[1].match(/>[^<]+</g)).toEqual([
      ">87,5 %<",
      ">Normal (100 %)<",
      ">112,5 %<",
      ">125 %<",
    ]);
  });

  it.each([
    ["compact", "Kompakt"],
    ["comfortable", "Komfortabel"],
    ["spacious", "Geräumig"],
  ])("offers three densities, %s chosen (GEL-236)", (density, name) => {
    fixture.density = density;
    try {
      const html = renderToStaticMarkup(<AppearanceSettings />);
      const group = html.match(
        /<div role="radiogroup" aria-label="Dichte"[^>]*>(.*?)<\/div>/,
      );
      const steps = [
        ...(group?.[1] ?? "").matchAll(
          /aria-checked="(true|false)"[^>]*>([^<]*)</g,
        ),
      ].map(([, checked, label]) => [label, checked === "true"]);
      expect(steps).toEqual(
        ["Kompakt", "Komfortabel", "Geräumig"].map((step) => [
          step,
          step === name,
        ]),
      );
    } finally {
      fixture.density = "comfortable";
    }
  });

  it("names the Gelabber presets in the interface language", () => {
    const de = renderToStaticMarkup(<AppearanceSettings />);
    expect(de).toContain("Dunkel<small>Gelabber Dunkel</small>");
    expect(de).toContain("Hell<small>Gelabber Hell</small>");
    setLocale("en", { persist: false });
    try {
      const en = renderToStaticMarkup(<AppearanceSettings />);
      expect(en).toContain("Dark<small>Gelabber Dark</small>");
      expect(en).toContain("Light<small>Gelabber Light</small>");
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("names the active theme as the gallery does", () => {
    const { doc } = fixture.themes;
    const active = (id: string) => {
      doc.active = id;
      return renderToStaticMarkup(<AppearanceSettings />);
    };
    setLocale("en", { persist: false });
    try {
      // A custom theme keeps the name its owner gave it.
      doc.customThemes = [
        {
          id: "custom-0b7e6c52-4d55-4c1e-9a43-3f1d8a2b9c10",
          name: "Mein Abend",
        },
      ];
      expect(active(doc.customThemes[0].id)).toContain(
        "Active now: Mein Abend.",
      );
      expect(active("nord")).toContain("Active now: Nord.");
    } finally {
      doc.active = "dark";
      doc.customThemes = [];
      setLocale("de", { persist: false });
    }
  });

  it("offers every text size in a select, the chosen one selected (GEL-259)", () => {
    fixture.chosen = "large";
    try {
      const html = renderToStaticMarkup(<AppearanceSettings />);
      const select = html.match(
        /<select[^>]*id="text-size"[^>]*>(.*?)<\/select>/,
      );
      expect(select?.[1].match(/<option[^>]*>[^<]*<\/option>/g)).toEqual([
        '<option value="75">75 %</option>',
        '<option value="90">90 %</option>',
        '<option value="compact">Normal (100 %)</option>',
        '<option value="standard">112,5 %</option>',
        '<option value="large" selected="">125 %</option>',
        '<option value="150">150 %</option>',
        '<option value="175">175 %</option>',
        '<option value="200">200 %</option>',
      ]);
      expect(html).toMatch(/<label for="text-size"[^>]*>Textgröße/);
      expect(html).not.toContain("zu schmal");
    } finally {
      fixture.chosen = "compact";
    }
  });

  it("says which text size a narrow window draws instead (GEL-259)", () => {
    fixture.chosen = "200";
    fixture.drawn = "large";
    try {
      expect(renderToStaticMarkup(<AppearanceSettings />)).toContain(
        "Dieses Fenster ist zu schmal für 200 %. Bis es breiter ist, gilt 125 %.",
      );
      setLocale("en", { persist: false });
      expect(renderToStaticMarkup(<AppearanceSettings />)).toContain(
        "This window is too narrow for 200%. Until it is wider, 125% is used.",
      );
    } finally {
      fixture.drawn = null;
      fixture.chosen = "compact";
      setLocale("de", { persist: false });
    }
  });
});
