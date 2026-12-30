import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { ThemeDefinition } from "../theme/model.ts";

const fixture = vi.hoisted(() => ({
  chosen: "compact",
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
      customThemes: [] as ThemeDefinition[],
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
      }),
      patch: vi.fn(),
    }),
  };
});
vi.mock("../interface/drawnScale.ts", async (original) => ({
  ...(await original<typeof import("../interface/drawnScale.ts")>()),
  useDrawnScale: () => fixture.drawn ?? fixture.chosen,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
vi.mock("../theme/account.ts", async (original) => ({
  ...(await original<typeof import("../theme/account.ts")>()),
  changeTheme: vi.fn(),
  retryThemes: vi.fn(),
  syncThemes: vi.fn(),
  useAccountThemes: () => fixture.themes,
}));

import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import { builtinTheme } from "../theme/presets.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";

const markup = () =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <AppearanceSettings />
    </QueryClientProvider>,
  );

describe("appearance settings", () => {
  it("offers the retry its theme sync message names", () => {
    // The conflict text says "Erneut anwenden"; this page needs the button.
    const html = markup();
    expect(html).toContain("Erneut anwenden übernimmt sie");
    expect(html).toMatch(/<button[^>]*>Erneut anwenden<\/button>/);
  });

  it("offers the messages' own text sizes (GEL-240)", () => {
    const select = markup().match(
      /<select[^>]*id="message-text-size"[^>]*>(.*?)<\/select>/,
    );
    expect(select?.[1].match(/>[^<]+</g)).toEqual([
      ">87,5 %<",
      ">Normal (100 %)<",
      ">112,5 %<",
      ">125 %<",
    ]);
  });

  /** The themes shown, and the one in use. */
  const shown = () => {
    const html = markup();
    const tiles = [
      ...html.matchAll(
        /aria-checked="(true|false)"(?:(?!<button).)*?theme-tile-name">([^<]*)</g,
      ),
    ];
    return {
      names: tiles.map(([, , name]) => name),
      chosen: tiles.find(([, checked]) => checked === "true")?.[2],
    };
  };

  it("shows its example on the account's 12-hour clock", () => {
    expect(markup()).toContain("18:42");
    setTimeFormat("h12");
    try {
      expect(markup()).toMatch(/6:42\s?PM/);
    } finally {
      setTimeFormat("auto");
    }
  });

  it("names the Gelabber presets in the interface language", () => {
    expect(shown().chosen).toBe("Gelabber Dunkel");
    setLocale("en", { persist: false });
    try {
      expect(shown().chosen).toBe("Gelabber Dark");
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("shows a few themes, always with the one in use", () => {
    const { doc } = fixture.themes;
    const few = shown().names.length;
    const last = { ...builtinTheme("nord"), name: "Mein Abend" };
    last.id = "custom-0b7e6c52-4d55-4c1e-9a43-3f1d8a2b9c10";
    doc.customThemes = [last];
    doc.active = last.id;
    try {
      expect(shown().chosen).toBe("Mein Abend");
      expect(shown().names).toHaveLength(few);
    } finally {
      doc.active = "dark";
      doc.customThemes = [];
    }
  });

  it("offers every text size in a select, the chosen one selected (GEL-259)", () => {
    fixture.chosen = "large";
    try {
      const html = markup();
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
      expect(markup()).toContain(
        "Dieses Fenster ist zu schmal für 200 %. Bis es breiter ist, gilt 125 %.",
      );
      setLocale("en", { persist: false });
      expect(markup()).toContain(
        "This window is too narrow for 200%. Until it is wider, 125% is used.",
      );
    } finally {
      fixture.drawn = null;
      fixture.chosen = "compact";
      setLocale("de", { persist: false });
    }
  });
});
