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
vi.mock("../components/emojiSupport.ts", () => ({
  useMissingEmoji: () => new Set(),
}));
vi.mock("../theme/account.ts", async (original) => ({
  ...(await original<typeof import("../theme/account.ts")>()),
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

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { ApiError } from "../api/client.ts";
import { signIn } from "../auth/session.testing.ts";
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
import { useDeviceTheme } from "../theme/device.ts";
import { builtinTheme } from "../theme/presets.ts";
import { previewTheme, useThemePreview } from "../theme/preview.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";
import "../index.css";

let stored: Record<string, boolean>;
let refuse: ApiError | null;
let typing: { style: string };

beforeEach(() => {
  signIn("u1", "Ada");
  stored = { autoplay_gifs: true, link_previews: false, reactions: true };
  refuse = null;
  typing = { style: "dots" };
  server.api.mockImplementation(
    async (path: string, options?: { method?: string; body?: object }) => {
      const put = options?.method === "PUT";
      if (put && refuse) throw refuse;
      if (path === "/me/typing-style") {
        if (put) typing = options.body as typeof typing;
        return typing;
      }
      if (path !== "/me/display-settings")
        throw new ApiError("not_found", 404, path);
      if (put) {
        stored = { ...stored, ...options.body };
      }
      return stored;
    },
  );
});
afterEach(() => {
  vi.restoreAllMocks();
  resetDisplaySettingsForTests();
  useInterfacePreferences.getState().patch({
    density: "comfortable",
    hdrLimit: false,
    saturation: "100",
    emoticons: false,
    defaultReaction: "👍",
    spoilers: "click",
  });
});

const settings = () => (
  <QueryClientProvider client={new QueryClient()}>
    <AppearanceSettings />
  </QueryClientProvider>
);
const unfold = () => page.getByText("Erweitert", { exact: true }).click();
const toggle = (name: RegExp) => page.getByRole("switch", { name });

// GEL-244: Settings › Appearance, "Nachrichten".
it("shows and saves what the account's messages show", async () => {
  await loadDisplaySettings();
  await render(settings());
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
  await render(settings());
  await toggle(/^GIFs automatisch abspielen/).click();
  await expect.element(page.getByText(/^Nicht gespeichert/)).toBeVisible();
  await expect.element(toggle(/^GIFs automatisch abspielen/)).toBeChecked();
});

it("offers no switches on a server that keeps none", async () => {
  server.api.mockRejectedValue(new ApiError("not_found", 404, ""));
  await loadDisplaySettings();
  await render(settings());
  await expect.element(page.getByText("Farbschema")).toBeVisible();
  expect(toggle(/^GIFs automatisch abspielen/).query()).toBeNull();
});

it("changes the density at once and keeps it on the device (GEL-236)", async () => {
  await render(
    <>
      <InterfacePreferences />
      {settings()}
    </>,
  );
  const steps = page.getByRole("radiogroup", { name: "Abstände" });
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
  await render(settings());
  await unfold();
  const select = page.getByRole("combobox", { name: /^Farbsättigung/ });
  await expect.element(select).toHaveValue("100");
  const accent = () =>
    getComputedStyle(document.querySelector(".theme-swatch em")!)
      .backgroundColor;
  expect(accent()).toBe("rgb(243, 183, 82)");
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
      {settings()}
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
  await unfold();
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
  await render(settings());
  await unfold();
  await expect.element(toggle(/^Akzentfarben von Servern/)).toBeVisible();
  expect(toggle(/^HDR-Helligkeit begrenzen/).query()).toBeNull();
});

// GEL-224: also the theme in use, whose radio is chosen already.
it.each(["Dunkel", "Hell"])(
  "ends a theme tried on when %s is chosen",
  async (name) => {
    vi.mocked(changeTheme).mockClear().mockResolvedValue(true);
    await render(settings());
    previewTheme({ kind: "file", theme: builtinTheme("nord") });
    await page.getByRole("radio", { name: new RegExp(`^${name}`) }).click();
    expect(useThemePreview.getState().preview).toBeNull();
    expect(changeTheme).toHaveBeenCalledTimes(name === "Hell" ? 1 : 0);
  },
);

// GEL-344.
it("converts emoticons only once switched on, and keeps that on the device", async () => {
  await render(settings());
  const convert = toggle(/^Emoticons wie :\) in Emojis umwandeln/);
  await expect.element(convert).not.toBeChecked();
  await userEvent.click(convert);
  await expect.element(convert).toBeChecked();
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { emoticons: true },
  );
});

it("changes what a double tap reacts with, and keeps that on the device (GEL-100)", async () => {
  const matches = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    matches(query === "(any-pointer: coarse)" ? "all" : query),
  );
  await render(settings());
  const button = (emoji: string) =>
    page.getByRole("button", { name: `Standardreaktion ändern: ${emoji}` });
  await userEvent.click(button("👍"));
  const picker = page.getByRole("dialog", { name: "Standardreaktion" });
  const search = picker.getByRole("searchbox", { name: "Emoji suchen" });
  await search.fill("Konfettibombe");
  await userEvent.click(
    picker.getByRole("button", { name: "Konfettibombe", exact: true }),
  );
  await expect.element(picker).not.toBeInTheDocument();
  await expect.element(button("🎉")).toBeVisible();
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { defaultReaction: "🎉" },
  );
});

it("keeps when spoilers show on the device (GEL-112)", async () => {
  await render(settings());
  const choice = page.getByRole("combobox", { name: "Spoiler anzeigen" });
  await expect.element(choice).toHaveValue("click");
  await choice.selectOptions("always");
  await expect.element(choice).toHaveValue("always");
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { spoilers: "always" },
  );
});

// GEL-81: "Meine Tippanzeige".
it("starts at the account's typing style and saves another one", async () => {
  await render(settings());
  const style = (name: string) =>
    page.getByRole("radio", { name, exact: true });
  await expect.element(style("Punkte")).toBeChecked();
  await style("Pulsieren").click();
  await expect.element(page.getByText("Gespeichert.")).toBeVisible();
  await expect.element(style("Pulsieren")).toBeChecked();
  expect(typing).toEqual({ style: "pulse" });
});

it("goes back to the stored typing style when the change is not saved", async () => {
  typing = { style: "still" };
  refuse = new ApiError("internal", 500, "");
  await render(settings());
  const style = (name: string) =>
    page.getByRole("radio", { name, exact: true });
  await expect.element(style("Stehende Punkte")).toBeChecked();
  await style("Punkte").click();
  await expect.element(page.getByText(/^Nicht gespeichert/)).toBeVisible();
  await expect.element(style("Stehende Punkte")).toBeChecked();
});

it("switches the accent colours of servers off (GEL-232)", async () => {
  vi.mocked(changeTheme).mockClear().mockResolvedValue(true);
  await render(settings());
  await unfold();
  const accents = toggle(/^Akzentfarben von Servern/);
  await expect.element(accents).toBeChecked();
  await accents.click();
  expect(changeTheme).toHaveBeenCalledExactlyOnceWith({
    kind: "serverAccents",
    on: false,
  });
});

it("keeps a theme to this device until that is switched off", async () => {
  vi.mocked(changeTheme).mockClear();
  await render(settings());
  await unfold();
  const own = toggle(/^Eigenes Theme auf diesem Gerät/);
  await expect.element(own).not.toBeChecked();
  await own.click();
  await page.getByRole("radio", { name: "Nord", exact: true }).click();
  await expect.poll(() => useDeviceTheme.getState().id).toBe("nord");
  await own.click();
  expect(useDeviceTheme.getState().id).toBeNull();
  // The account never heard of it.
  expect(changeTheme).not.toHaveBeenCalled();
});
