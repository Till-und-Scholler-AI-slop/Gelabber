import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));
vi.mock("../theme/account.ts", () => ({
  changeTheme: vi.fn(),
  retryThemes: vi.fn(),
  syncThemes: vi.fn(),
  useAccountThemes: () => ({
    owner: "u1",
    doc: {
      version: 2,
      revision: 1,
      active: "dark",
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: [],
    },
    pending: null,
    status: "synced",
    error: null,
  }),
}));

import { ApiError } from "../api/client.ts";
import { InterfacePreferences } from "../interface/InterfacePreferences.tsx";
import {
  parsePreferences,
  useInterfacePreferences,
} from "../interface/preferences.ts";
import {
  loadDisplaySettings,
  resetDisplaySettingsForTests,
} from "../messages/displaySettings.ts";
import { changeTheme } from "../theme/account.ts";
import { builtinTheme } from "../theme/presets.ts";
import { previewTheme, useThemePreview } from "../theme/preview.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";
import "../index.css";

let stored: Record<string, boolean>;
let refuse: ApiError | null;

beforeEach(() => {
  stored = { autoplay_gifs: true, link_previews: false, reactions: true };
  refuse = null;
  server.api.mockImplementation(
    async (path: string, options?: { method?: string; body?: object }) => {
      if (path !== "/me/display-settings")
        throw new ApiError("not_found", 404, path);
      if (options?.method === "PUT") {
        if (refuse) throw refuse;
        stored = { ...stored, ...options.body };
      }
      return stored;
    },
  );
});
afterEach(() => {
  vi.restoreAllMocks();
  resetDisplaySettingsForTests();
  useInterfacePreferences
    .getState()
    .patch({ density: "comfortable", hdrLimit: false, saturation: "100" });
});

const toggle = (name: RegExp) => page.getByRole("switch", { name });

// GEL-244: Settings › Appearance, "Nachrichten".
it("shows and saves what the account's messages show", async () => {
  await loadDisplaySettings();
  await render(<AppearanceSettings />);
  await expect.element(toggle(/^GIFs automatisch abspielen/)).toBeChecked();
  await expect.element(toggle(/^Link-Vorschauen anzeigen/)).not.toBeChecked();
  await toggle(/^Reaktionen anzeigen/).click();
  await expect.element(page.getByText("Gespeichert.")).toBeVisible();
  await expect.element(toggle(/^Reaktionen anzeigen/)).not.toBeChecked();
  expect(stored).toEqual({
    autoplay_gifs: true,
    link_previews: false,
    reactions: false,
  });
});

it("turns a switch back when it could not be saved", async () => {
  await loadDisplaySettings();
  refuse = new ApiError("internal", 500, "");
  await render(<AppearanceSettings />);
  await toggle(/^GIFs automatisch abspielen/).click();
  await expect.element(page.getByText(/^Nicht gespeichert/)).toBeVisible();
  await expect.element(toggle(/^GIFs automatisch abspielen/)).toBeChecked();
});

it("offers no switches on a server that keeps none", async () => {
  server.api.mockRejectedValue(new ApiError("not_found", 404, ""));
  await loadDisplaySettings();
  await render(<AppearanceSettings />);
  await expect.element(page.getByText("Farbschema")).toBeVisible();
  expect(toggle(/^GIFs automatisch abspielen/).query()).toBeNull();
});

it("changes the density at once and keeps it on the device (GEL-236)", async () => {
  await render(
    <>
      <InterfacePreferences />
      <AppearanceSettings />
    </>,
  );
  const steps = page.getByRole("radiogroup", { name: "Dichte" });
  const step = (name: string) => steps.getByRole("radio", { name });
  await expect.element(step("Komfortabel")).toBeChecked();

  for (const [name, density] of [
    ["Geräumig", "spacious"],
    ["Kompakt", "compact"],
  ] as const) {
    await userEvent.click(step(name));
    await expect.element(step(name)).toBeChecked();
    expect(document.documentElement.dataset.density).toBe(density);
    const saved = JSON.parse(localStorage.getItem("gelabber.interface")!);
    expect(parsePreferences(saved).density).toBe(density);
  }
});

it("fades the colours at once and keeps the step on the device (GEL-248)", async () => {
  await render(<AppearanceSettings />);
  const select = page.getByRole("combobox", { name: /^Farbsättigung/ });
  await expect.element(select).toHaveValue("100");
  const accent = () =>
    getComputedStyle(document.querySelector(".settings-mode-swatch em")!)
      .backgroundColor;
  expect(accent()).toBe("rgb(232, 166, 56)");
  await select.selectOptions("0");
  await expect.element(select).toHaveValue("0");
  expect(accent()).toMatch(/^rgb\((\d+), \1, \1\)$/);
  const saved = JSON.parse(localStorage.getItem("gelabber.interface")!);
  expect(parsePreferences(saved).saturation).toBe("0");
});

// GEL-255: what messages, link previews and the image viewer (a dialog) show.
it("keeps pictures and videos in standard range while HDR is limited", async () => {
  await render(
    <>
      <InterfacePreferences />
      <AppearanceSettings />
      <div className="lr-message-row">
        <img alt="" data-hdr />
        <video data-hdr />
      </div>
      <article className="lr-preview">
        <img alt="" data-hdr />
      </article>
      <dialog className="lr-lightbox">
        <img alt="" data-hdr />
      </dialog>
    </>,
  );
  const ranges = () =>
    [...document.querySelectorAll("[data-hdr]")].map((media) =>
      getComputedStyle(media).getPropertyValue("dynamic-range-limit"),
    );
  const limit = toggle(/^HDR-Helligkeit begrenzen/);
  await expect.element(limit).not.toBeChecked();
  expect(ranges()).toEqual(Array(4).fill("no-limit"));

  await limit.click();
  await expect.element(limit).toBeChecked();
  expect(ranges()).toEqual(Array(4).fill("standard"));
  const saved = JSON.parse(localStorage.getItem("gelabber.interface")!);
  expect(parsePreferences(saved).hdrLimit).toBe(true);
});

it("offers no HDR limit in a browser that has none (GEL-255)", async () => {
  const supports = CSS.supports.bind(CSS);
  vi.spyOn(CSS, "supports").mockImplementation(
    (...query: [string, string?]) =>
      query[0] !== "dynamic-range-limit" &&
      supports(...(query as [string, string])),
  );
  await render(<AppearanceSettings />);
  await expect.element(page.getByText("Farbschema")).toBeVisible();
  expect(toggle(/^HDR-Helligkeit begrenzen/).query()).toBeNull();
});

it("links the page on keyboard use and accessibility (GEL-255)", async () => {
  await render(<AppearanceSettings />);
  await expect
    .element(page.getByRole("link", { name: "Tastatur und Barrierefreiheit" }))
    .toHaveAttribute("href", "/de/barrierefreiheit");
});

// GEL-224: also the theme in use, whose radio is chosen already.
it.each(["Dunkel", "Hell"])(
  "ends a theme tried on when %s is chosen",
  async (name) => {
    vi.mocked(changeTheme).mockClear().mockResolvedValue(true);
    await render(<AppearanceSettings />);
    previewTheme({ kind: "file", theme: builtinTheme("nord") });
    await page.getByRole("radio", { name: new RegExp(`^${name}`) }).click();
    expect(useThemePreview.getState().preview).toBeNull();
    expect(changeTheme).toHaveBeenCalledTimes(name === "Hell" ? 1 : 0);
  },
);
