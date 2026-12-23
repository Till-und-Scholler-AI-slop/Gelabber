import { afterEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ThemeDefinition } from "./model.ts";

const mine: ThemeDefinition = {
  version: 1,
  id: "custom-0b7e6c52-4d55-4c1e-9a43-3f1d8a2b9c10",
  name: "Mein Abend",
  mode: "dark",
  style: "soft",
  colors: {
    background: "#101418",
    panel: "#151a20",
    surface: "#1c232b",
    rail: "#0b0e12",
    text: "#e6e9ee",
    muted: "#9aa4b0",
    accent: "#6cb6ff",
    border: "#2a323c",
  },
};

vi.mock("@tanstack/react-router", () => ({ useBlocker: () => {} }));
vi.mock("./account.ts", () => ({
  changeTheme: vi.fn(),
  discardPendingTheme: vi.fn(),
  retryThemes: vi.fn(),
  syncThemes: vi.fn(),
  useAccountThemes: () => ({
    owner: "u1",
    doc: { version: 1, revision: 1, active: "dark", customThemes: [mine] },
    pending: null,
    status: "idle",
    error: null,
  }),
}));

import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import { ThemesPanel } from "./ThemesPanel.tsx";

afterEach(() => {
  setLocale("de", { persist: false });
  setTimeFormat("auto");
});

describe("themes panel", () => {
  it("previews messages on the account's 12-hour clock", async () => {
    setTimeFormat("h12");
    await render(<ThemesPanel />);
    await expect.element(page.getByText("6:42 PM").last()).toBeVisible();
    expect(page.getByText("18:42").all()).toEqual([]);
  });

  it.each([
    [
      "en",
      "Gelabber Dark",
      "Gelabber Light",
      "Copy as custom theme",
      "Gelabber Dark – Custom",
    ],
    [
      "de",
      "Gelabber Dunkel",
      "Gelabber Hell",
      "Als eigenes Theme kopieren",
      "Gelabber Dunkel – Eigene",
    ],
  ] as const)(
    "names the Gelabber presets in %s, and copies under one label",
    async (locale, dark, light, copy, copied) => {
      setLocale(locale, { persist: false });
      const screen = await render(<ThemesPanel />);
      const gallery = page.getByRole("radiogroup", {
        name: "Themes",
        exact: true,
      });
      await expect
        .element(gallery.getByText(dark, { exact: true }))
        .toBeVisible();
      await expect
        .element(gallery.getByText(light, { exact: true }))
        .toBeVisible();
      // Proper names, and the account's own theme, stay as they are.
      await expect
        .element(gallery.getByText("Nord", { exact: true }))
        .toBeVisible();
      await expect
        .element(gallery.getByText("Mein Abend", { exact: true }))
        .toBeVisible();
      await expect
        .element(page.getByRole("heading", { name: dark }))
        .toBeVisible();

      // The toolbar and the chosen theme offer the same copy.
      const copies = page.getByRole("button", { name: copy });
      expect(copies.all()).toHaveLength(2);
      await copies.first().click();
      await expect
        .element(page.getByRole("textbox", { name: "Name" }))
        .toHaveValue(copied);
      screen.unmount();
    },
  );
});
