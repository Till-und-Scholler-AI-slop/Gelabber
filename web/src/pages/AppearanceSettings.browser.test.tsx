import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", () => ({ Link: () => null }));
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
      customThemes: [],
    },
    pending: null,
    status: "synced",
    error: null,
  }),
}));

import { InterfacePreferences } from "../interface/InterfacePreferences.tsx";
import {
  parsePreferences,
  useInterfacePreferences,
} from "../interface/preferences.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";

afterEach(() =>
  useInterfacePreferences.getState().patch({ density: "comfortable" }),
);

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
