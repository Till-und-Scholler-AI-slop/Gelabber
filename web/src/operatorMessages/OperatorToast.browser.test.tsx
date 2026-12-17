import { QueryClient } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import { MessageToasts } from "../components/MessageToasts.tsx";
import "../components/ui/ui.css";
import "../index.css";
import { useMessageToasts } from "../messages/toasts.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { announceOperatorMessage } from "./notices.ts";

beforeEach(() => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  useMediaSettings.setState({ messageToasts: true, desktopNotify: false });
  useMessageToasts.setState({ toasts: [] });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useMessageToasts.setState({ toasts: [] });
});

// GEL-191: the popup of an official message leads to the operators' page.
describe("the popup of an official message", () => {
  it("opens the operators' conversation, not a direct message", async () => {
    const root = createRootRoute({
      component: () => (
        <>
          <MessageToasts />
          <Outlet />
        </>
      ),
    });
    const home = createRoute({
      getParentRoute: () => root,
      path: "/",
      component: () => null,
    });
    const operator = createRoute({
      getParentRoute: () => root,
      path: "/d/operator",
      component: () => <h1>Betreiber</h1>,
    });
    const dm = createRoute({
      getParentRoute: () => root,
      path: "/d/$channelId",
      component: () => <h1>Direktnachricht</h1>,
    });
    const router = createRouter({
      routeTree: root.addChildren([home, operator, dm]),
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    await render(<RouterProvider router={router as never} />);

    const now = new Date();
    announceOperatorMessage(
      {
        id: "00000000-0000-4000-8000-0000000000e1",
        content: "Willkommen bei uns.",
        created_at: now.toISOString(),
      },
      {
        client: new QueryClient(),
        stamp: { userId: "lena", generation: 0 },
        instance: "gelabber.example",
        viewing: false,
        serverNow: now.getTime(),
        open: () => {},
      },
    );

    const popup = page.getByRole("button", { name: /Willkommen bei uns\./ });
    await expect.element(popup).toBeVisible();
    await popup.click();
    await expect
      .element(page.getByRole("heading", { name: "Betreiber" }))
      .toBeVisible();
    expect(router.state.location.pathname).toBe("/d/operator");
  });
});
