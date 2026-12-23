// The account's time format (GEL-260): from its setting, or from another
// device, to the times on screen.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

const { api, frames } = vi.hoisted(() => ({
  api: vi.fn(),
  frames: new Set<(frame: unknown) => void>(),
}));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
vi.mock("../ws/client.ts", async (original) => ({
  ...(await original<typeof import("../ws/client.ts")>()),
  getGateway: () => ({
    onAccount: (listener: (frame: unknown) => void) => {
      frames.add(listener);
      return () => frames.delete(listener);
    },
  }),
}));

import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { TimeMention } from "../components/TimeMention.tsx";
import { useAccountLocaleBridge } from "../i18n/account.ts";
import { setLocale, setTimeFormat } from "../i18n/locale.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";

const lena: User = {
  id: "u1",
  email: "lena@example.com",
  name: "Lena",
  username: "lena",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "en",
  time_format: "auto",
};

const client = new QueryClient({
  defaultOptions: { queries: { enabled: false, retry: false } },
});
const at = new Date(2026, 10, 20, 20).getTime() / 1000;

function Page() {
  useAccountLocaleBridge();
  return (
    <QueryClientProvider client={client}>
      <AppearanceSettings />
      <TimeMention at={at} style="t" interactive={false} />
    </QueryClientProvider>
  );
}

const mention = () => document.querySelector(".lr-md-time")?.textContent;

beforeEach(() => {
  setLocale("en", { persist: false });
  useSession.setState({ status: "authenticated", user: lena });
});
afterEach(() => {
  api.mockReset();
  useSession.setState({ status: "unknown", user: null });
  setLocale("de", { persist: false });
  setTimeFormat("auto");
});

describe("the time format", () => {
  it("shows at once, saves with the account and follows other devices", async () => {
    api.mockImplementation((path: string) =>
      path === "/me/locale"
        ? Promise.resolve({ locale: "en", time_format: "h12" })
        : new Promise(() => {}),
    );
    const router = createRouter({
      routeTree: createRootRoute({ component: Page }),
      history: createMemoryHistory(),
    });
    const screen = await render(<RouterProvider router={router as never} />);
    const choice = screen.getByRole("combobox", { name: /^Time format/ });
    await expect.element(choice).toHaveValue("auto");
    expect(mention()).toBe("20:00");

    await choice.selectOptions("12-hour");
    await expect
      .element(screen.getByText("Times look like this: 2:30 pm"))
      .toBeVisible();
    expect(mention()).toBe("8:00 pm");
    expect(api).toHaveBeenCalledWith("/me/locale", {
      method: "PUT",
      body: { time_format: "h12" },
    });
    await expect.element(screen.getByText("Saved.")).toBeVisible();

    for (const listener of frames) listener({ op: "tf", f: "h23" });
    await expect.element(choice).toHaveValue("h23");
    expect(mention()).toBe("20:00");
    expect(useSession.getState().user?.time_format).toBe("h23");
  });
});
