import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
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
const account = vi.hoisted(() => ({
  change: vi.fn<(op: unknown) => Promise<boolean>>(async () => true),
  active: "dark",
  customThemes: 1,
}));
vi.mock("./account.ts", async (importOriginal) => {
  const state = () => ({
    owner: "u1",
    doc: {
      version: 2,
      revision: 1,
      active: account.active,
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: Array.from({ length: account.customThemes }, () => mine),
    },
    pending: null,
    status: "ready",
    error: "",
  });
  return {
    ...(await importOriginal<typeof import("./account.ts")>()),
    changeTheme: account.change,
    discardPendingTheme: vi.fn(),
    retryThemes: vi.fn(),
    syncThemes: vi.fn(),
    useAccountThemes: Object.assign(state, { getState: state }),
  };
});

import { dismissContrastHint, useContrastHintReset } from "./contrast.ts";
import { setDeviceTheme, useDeviceTheme } from "./device.ts";
import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { keepFileTheme } from "./keep.ts";
import { COLOR_KEYS, contrast, contrastIssues } from "./model.ts";
import { forgetThemePreview, useThemePreview } from "./preview.ts";
import { ThemePreviewBar } from "./ThemePreviewBar.tsx";
import { ThemesPanel } from "./ThemesPanel.tsx";

/** The shell: the bar stays, the settings come and go. */
const shell = (settings: boolean) => (
  <QueryClientProvider client={new QueryClient()}>
    <ThemePreviewBar />
    {settings ? <ThemesPanel /> : <textarea aria-label="Nachricht" />}
  </QueryClientProvider>
);

afterEach(() => {
  vi.unstubAllGlobals();
  forgetThemePreview();
  clearToasts();
  account.customThemes = 1;
  setLocale("de", { persist: false });
  setDeviceTheme(null);
  account.active = "dark";
  account.change.mockClear();
  setTimeFormat("auto");
});

describe("themes panel", () => {
  it("previews messages on the account's 12-hour clock", async () => {
    setTimeFormat("h12");
    await render(shell(true));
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
      const screen = await render(shell(true));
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

  it("picks a light and a dark theme for System", async () => {
    account.active = "system";
    await render(shell(true));
    const light = page.getByRole("combobox", { name: "Hell", exact: true });
    const dark = page.getByRole("combobox", { name: "Dunkel", exact: true });
    await expect.element(light).toHaveValue("light");
    await expect.element(dark).toHaveValue("dark");
    // Each lists its own mode, the account's own themes included.
    const names = (select: typeof light) =>
      [...(select.element() as HTMLSelectElement).options].map((o) => o.text);
    expect(names(light)).toContain("Gelabber Hell mit dunklen Seitenleisten");
    expect(names(light)).not.toContain("Nord");
    expect(names(dark)).toEqual(expect.arrayContaining(["Nord", mine.name]));
    await dark.selectOptions(mine.name);
    expect(account.change).toHaveBeenCalledExactlyOnceWith({
      kind: "system",
      system: { light: "light", dark: mine.id },
    });
  });

  it("switches the accent colours of servers off (GEL-232)", async () => {
    await render(shell(true));
    const accents = page.getByRole("switch", {
      name: /^Akzentfarben von Servern/,
    });
    await expect.element(accents).toBeChecked();
    await accents.click();
    expect(account.change).toHaveBeenCalledExactlyOnceWith({
      kind: "serverAccents",
      on: false,
    });
  });

  it("keeps a theme to this device until that is switched off", async () => {
    await render(shell(true));
    const own = page.getByRole("switch", {
      name: /^Auf diesem Gerät ein anderes Theme verwenden/,
    });
    await expect.element(own).not.toBeChecked();
    await own.click();
    await page.getByRole("radio", { name: /Nord/ }).click();
    await page.getByRole("button", { name: "Behalten" }).click();
    expect(useDeviceTheme.getState().id).toBe("nord");
    await own.click();
    expect(useDeviceTheme.getState().id).toBeNull();
    // The account never heard of it.
    expect(account.change).not.toHaveBeenCalled();
  });

  it("gives a custom theme its own sidebar text", async () => {
    account.active = mine.id;
    await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    const field = page.getByLabelText("Seitenleisten: Text Hexwert");
    await expect.element(field).not.toBeInTheDocument();
    await page
      .getByRole("switch", { name: "Eigene Textfarben für die Seitenleisten" })
      .click();
    await expect.element(field).toBeVisible();
    await page.getByRole("button", { name: /speichern/i }).click();
    expect(account.change).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        kind: "save",
        theme: {
          ...mine,
          version: 2,
          colors: {
            ...mine.colors,
            sidebarText: mine.colors.text,
            sidebarMuted: mine.colors.muted,
          },
        },
      }),
    );
  });

  // GEL-229: text has to stay readable on every point of a gradient.
  it("offers every style a theme can have", async () => {
    account.active = mine.id;
    await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    const style = page.getByRole("combobox", { name: "Stil" });
    await expect.element(style).toBeVisible();
    expect(
      [...(style.element() as HTMLSelectElement).options].map(
        (option) => option.value,
      ),
    ).toEqual(["clear", "soft", "terminal"]);
  });

  it("saves a gradient only once its contrast is right", async () => {
    account.active = mine.id;
    await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    await page.getByRole("switch", { name: "Verlauf im Hintergrund" }).click();
    const second = page.getByLabelText("Hintergrund: zweite Farbe Hexwert");
    await expect.element(second).toBeVisible();
    await page
      .getByRole("combobox", { name: /Hintergrund: Richtung/ })
      .selectOptions("Unten rechts");
    const unreadable = contrast(mine.colors.text, "#ffffff") < 4.5;
    await second.fill(unreadable ? "#ffffff" : "#000000");
    const save = page.getByRole("button", { name: "Speichern und anwenden" });
    await expect.element(save).toBeDisabled();
    await expect
      .element(
        page.getByText(/Ein Theme mit Verlauf lässt sich erst speichern/),
      )
      .toBeVisible();
    await page.getByRole("button", { name: "Kontraste verbessern" }).click();
    const { theme } = useThemePreview.getState().draft!;
    expect(contrastIssues(theme)).toEqual([]);
    expect(theme.gradients).toMatchObject({ background: { angle: 135 } });
    await save.click();
    expect(account.change).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ kind: "save", theme }),
    );
  });

  it("keeps a theme tried on while looking around, until Esc", async () => {
    const screen = await render(shell(true));
    await page.getByRole("radio", { name: /Nord/ }).click();
    const bar = page.getByRole("region", { name: "Angezeigtes Theme" });
    await expect
      .element(bar.getByRole("status"))
      .toHaveTextContent("„Nord“ wird angezeigt");
    await screen.rerender(shell(false));
    await expect.element(bar).toBeVisible();

    // This Esc is the bar's alone: a channel would be marked as read.
    const beyond = vi.fn((event: KeyboardEvent) => event.defaultPrevented);
    window.addEventListener("keydown", beyond);
    await page.getByLabelText("Nachricht").click();
    await userEvent.keyboard("{Escape}");
    window.removeEventListener("keydown", beyond);
    await expect.element(bar).not.toBeInTheDocument();
    expect(beyond).toHaveReturnedWith(true);
    expect(account.change).not.toHaveBeenCalled();
  });

  it("tries a draft on in the app and still has it afterwards", async () => {
    account.active = mine.id;
    const screen = await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    await page.getByRole("textbox", { name: "Name" }).fill("Mein Morgen");
    await page.getByRole("button", { name: "Anprobieren" }).click();
    await screen.rerender(shell(false));
    const bar = page.getByRole("region", { name: "Angezeigtes Theme" });
    await expect
      .element(bar.getByRole("status"))
      .toHaveTextContent("„Mein Morgen“ wird angezeigt");
    await bar.getByRole("button", { name: "Zurück" }).click();
    await expect.element(bar).not.toBeInTheDocument();
    await screen.rerender(shell(true));
    await expect
      .element(page.getByRole("textbox", { name: "Name" }))
      .toHaveValue("Mein Morgen");
    expect(account.change).not.toHaveBeenCalled();
  });

  it("rolls eight new colours into the draft without saving it", async () => {
    account.active = mine.id;
    await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    await page.getByRole("button", { name: "Zufällige Farben" }).click();
    const draft = useThemePreview.getState().draft!.theme;
    for (const key of COLOR_KEYS)
      expect(draft.colors[key]).not.toBe(mine.colors[key]);
    expect(draft).toMatchObject({ name: mine.name, style: mine.style });
    expect(contrastIssues(draft)).toEqual([]);
    expect(account.change).not.toHaveBeenCalled();
  });

  it("takes a colour from the screen only where the browser can", async () => {
    account.active = mine.id;
    vi.stubGlobal(
      "EyeDropper",
      class {
        open = async () => ({ sRGBHex: "#12AB34" });
      },
    );
    const screen = await render(shell(true));
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    const dropper = page.getByRole("button", {
      name: "Akzent vom Bildschirm aufnehmen",
    });
    await dropper.click();
    await expect
      .element(page.getByLabelText("Akzent Hexwert"))
      .toHaveValue("#12ab34");
    Reflect.deleteProperty(window, "EyeDropper");
    await screen.rerender(shell(false));
    await screen.rerender(shell(true));
    await expect
      .element(page.getByLabelText("Akzent Hexwert"))
      .toBeInTheDocument();
    await expect.element(dropper).not.toBeInTheDocument();
  });

  it("keeps a theme from a file as a new one, up to fifty", async () => {
    await keepFileTheme(mine);
    expect(account.change).toHaveBeenCalledExactlyOnceWith({
      kind: "save",
      keepActive: false,
      theme: { ...mine, id: expect.not.stringMatching(mine.id) },
    });
    account.customThemes = 50;
    await keepFileTheme(mine);
    expect(account.change).toHaveBeenCalledOnce();
    expect(useToasts.getState().toasts.at(-1)?.message).toBe(
      "Du kannst höchstens 50 eigene Themes speichern.",
    );
  });
});

// GEL-248: the system asks for more contrast.
describe("the high-contrast hint", () => {
  /** The system's setting. Chromium's own emulation tells a page of a change
   * only with its next frame, which a page beside others may not get soon. */
  class SystemContrast extends EventTarget {
    matches = true;
    set(more: boolean) {
      this.matches = more;
      this.dispatchEvent(new Event("change"));
    }
  }
  let system: SystemContrast;
  beforeEach(() => {
    system = new SystemContrast();
    const { matchMedia } = window;
    vi.spyOn(window, "matchMedia").mockImplementation((query) =>
      query === "(prefers-contrast: more)"
        ? (system as unknown as MediaQueryList)
        : matchMedia.call(window, query),
    );
  });
  afterEach(() => {
    dismissContrastHint(false);
    vi.restoreAllMocks();
  });
  function App({ themes = true }: { themes?: boolean }) {
    useContrastHintReset();
    return shell(themes);
  }
  const hint = page.getByText("Dein Gerät ist auf mehr Kontrast eingestellt.");
  const use = (name: string) =>
    page.getByRole("button", { name: `„${name}“ verwenden` });

  it.each([
    ["dark", "Hoher Kontrast dunkel", "high-contrast-dark"],
    ["rose-pine", "Hoher Kontrast hell", "high-contrast-light"],
  ])(
    "offers %s the preset of its mode, and switches only then",
    async (...row) => {
      const [active, name, id] = row;
      account.active = active;
      await render(<App />);
      await expect.element(hint).toBeVisible();
      expect(account.change).not.toHaveBeenCalled();
      await use(name).click();
      expect(account.change).toHaveBeenCalledExactlyOnceWith({
        kind: "apply",
        id,
      });
    },
  );

  it("switches this device alone while it has a theme of its own", async () => {
    setDeviceTheme("nord");
    await render(<App />);
    await use("Hoher Kontrast dunkel").click();
    await expect.element(hint).not.toBeInTheDocument();
    expect(useDeviceTheme.getState().id).toBe("high-contrast-dark");
    expect(account.change).not.toHaveBeenCalled();
  });

  it("says nothing with a high-contrast theme or without the system's request", async () => {
    account.active = "high-contrast-light";
    const screen = await render(<App />);
    await expect
      .element(page.getByRole("heading", { name: "Hoher Kontrast hell" }))
      .toBeVisible();
    await expect.element(hint).not.toBeInTheDocument();
    account.active = "dark";
    system.set(false);
    await screen.rerender(<App />);
    await expect
      .element(page.getByRole("heading", { name: "Gelabber Dunkel" }))
      .toBeVisible();
    await expect.element(hint).not.toBeInTheDocument();
  });

  it("stays away after Not now until the system asks anew", async () => {
    const screen = await render(<App />);
    await page.getByRole("button", { name: "Nicht jetzt" }).click();
    await expect.element(hint).not.toBeInTheDocument();
    // Also when the area opens again.
    await screen.rerender(<App themes={false} />);
    await screen.rerender(<App />);
    await expect
      .element(page.getByRole("heading", { name: "Gelabber Dunkel" }))
      .toBeVisible();
    await expect.element(hint).not.toBeInTheDocument();
    // Off and on again while the area is closed.
    await screen.rerender(<App themes={false} />);
    system.set(false);
    system.set(true);
    await screen.rerender(<App />);
    await expect.element(hint).toBeVisible();
  });
});
