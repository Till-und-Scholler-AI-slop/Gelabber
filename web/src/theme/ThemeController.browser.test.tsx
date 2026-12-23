import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useAccountThemes } from "./account.ts";
import { builtinTheme } from "./presets.ts";
import { useServerAccent } from "./serverAccent.ts";
import { applyDefinition } from "./theme.ts";
import { ThemeController } from "./ThemeController.tsx";

const TEAL = "#3aa89f";
const before = useAccountThemes.getState();
const { motion } = useInterfacePreferences.getState();
const pick = (active: string) =>
  useAccountThemes.setState(({ doc }) => ({ doc: { ...doc, active } }));
const painted = (name: string) =>
  document.documentElement.style.getPropertyValue(name);

/** The crossfades the page started; the browser calls each back once it has
 * its picture of the old page, some frames later. */
let crossfades: ViewTransitionUpdateCallback[] = [];
beforeEach(() => {
  crossfades = [];
  vi.spyOn(document, "startViewTransition").mockImplementation((update) => {
    crossfades.push(update as ViewTransitionUpdateCallback);
    return { ready: Promise.resolve() } as unknown as ViewTransition;
  });
  useInterfacePreferences.getState().patch({ motion: "full" });
  useSession.setState({ status: "anonymous", user: null });
  useServerAccent.setState({ accent: null });
});
afterEach(() => {
  vi.restoreAllMocks();
  useInterfacePreferences.getState().patch({ motion });
  useAccountThemes.setState(before);
  useServerAccent.setState({ accent: null });
  useSession.setState({ status: "unknown", user: null });
  applyDefinition(builtinTheme("dark"));
});

it("keeps a server's accent that arrives while a theme fades in (GEL-232)", async () => {
  pick("dark");
  await render(<ThemeController />);
  pick("nord");
  await expect.poll(() => crossfades.length).toBe(1);
  useServerAccent.setState({ accent: TEAL });
  await expect.poll(() => painted("--lr-accent")).toBe(TEAL);
  await crossfades[0]!();
  expect(painted("--lr-accent")).toBe(TEAL);
  expect(painted("--lr-bg")).toBe(builtinTheme("nord").colors.background);
});

it("drops a server's accent that is left while a theme fades in (GEL-232)", async () => {
  const own = builtinTheme("nord").colors.accent;
  useServerAccent.setState({ accent: TEAL });
  pick("dark");
  await render(<ThemeController />);
  pick("nord");
  await expect.poll(() => crossfades.length).toBe(1);
  useServerAccent.setState({ accent: null });
  await expect.poll(() => painted("--lr-accent")).toBe(own);
  await crossfades[0]!();
  expect(painted("--lr-accent")).toBe(own);
});

it("is no error when the next theme cuts a crossfade short (GEL-758)", async () => {
  vi.mocked(document.startViewTransition).mockImplementation(() => {
    crossfades.push(() => {});
    const ready = Promise.reject(new DOMException("skipped", "AbortError"));
    return { ready } as unknown as ViewTransition;
  });
  const unhandled: unknown[] = [];
  const note = (event: PromiseRejectionEvent) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    unhandled.push(event.reason);
  };
  window.addEventListener("unhandledrejection", note, { capture: true });
  try {
    pick("dark");
    await render(<ThemeController />);
    pick("nord");
    await expect.poll(() => crossfades.length).toBe(1);
    // The browser reports them in order: once this one is in, so is any before.
    void Promise.reject("the test's own");
    await expect.poll(() => unhandled).toContain("the test's own");
    expect(unhandled).toEqual(["the test's own"]);
  } finally {
    window.removeEventListener("unhandledrejection", note, { capture: true });
  }
});
