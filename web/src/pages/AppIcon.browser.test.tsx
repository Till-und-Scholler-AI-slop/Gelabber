// The app icon this device chose (GEL-214), from its setting to the logos.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, describe, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import {
  APP_ICONS,
  parsePreferences,
  useInterfacePreferences,
} from "../interface/preferences.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";
import { AppPlaceholder, AuthFrame } from "./AuthLayout.tsx";

const client = new QueryClient({
  defaultOptions: { queries: { enabled: false, retry: false } },
});

function Page() {
  return (
    <QueryClientProvider client={client}>
      <AppearanceSettings />
      <AuthFrame>{null}</AuthFrame>
      <AppPlaceholder />
    </QueryClientProvider>
  );
}

const pictures = () =>
  ['[data-setting="app-icon"]', ".auth-brand", ".app-placeholder"].map(
    (place) => document.querySelector(`${place} img`)?.getAttribute("src"),
  );

afterEach(() => {
  useInterfacePreferences.getState().patch({ appIcon: "amber" });
});

describe("the app icon", () => {
  it("shows the chosen variant everywhere and keeps it on the device", async () => {
    const router = createRouter({
      routeTree: createRootRoute({ component: Page }),
      history: createMemoryHistory(),
    });
    const screen = await render(<RouterProvider router={router as never} />);
    await screen.getByText("Erweitert", { exact: true }).click();
    const choice = screen.getByRole("combobox", { name: /^App-Symbol/ });
    await expect.element(choice).toHaveValue("amber");
    expect(pictures()).toEqual(Array(3).fill(APP_ICONS.amber));

    await choice.selectOptions("Hell");
    await expect.element(choice).toHaveValue("light");
    expect(pictures()).toEqual(Array(3).fill(APP_ICONS.light));
    // The other choices of the device stay as they were.
    const stored = JSON.parse(localStorage.getItem("gelabber.interface")!);
    expect(parsePreferences(stored)).toEqual({
      ...parsePreferences(null),
      appIcon: "light",
    });
  });
});
