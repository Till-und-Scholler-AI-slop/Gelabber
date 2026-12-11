import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  themes: {
    owner: "u1",
    doc: {
      version: 1,
      revision: 1,
      active: "dark",
      customThemes: [] as { id: string; name: string }[],
    },
    pending: { kind: "apply", id: "light" } as unknown,
    status: "conflict",
    error:
      "Auf einem anderen Gerät geändert. Deine Änderung bleibt erhalten. Erneut anwenden übernimmt sie auf den aktuellen Stand.",
  },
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
        expect(html).toContain(`<span class="ui-choice-text">${deutsch}`);
        expect(html).toContain(`<span class="ui-choice-text">${english}`);
        expect(html).toMatch(
          new RegExp(
            `name="ui-language" checked=""/><span class="ui-choice-text">${
              locale === "de" ? "Deutsch" : "English"
            }`,
          ),
        );
      } finally {
        setLocale("de", { persist: false });
      }
    },
  );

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
});
