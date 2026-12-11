// GEL-265: the DM sidebar's heading leads to the overview (`/d`), where
// "Freunde" is, while the rail's tile opens the last conversation.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../friends/queries.ts", () => ({
  useFriends: () => ({ data: { friends: [], incoming: [], outgoing: [] } }),
  useDmRequests: () => ({ data: [] }),
}));
vi.mock("./UserPanel.tsx", () => ({ UserPanel: () => null }));

import { DmSidebar } from "./DmSidebar.tsx";

describe("the DM sidebar's heading", () => {
  it("leads from a conversation to the overview", async () => {
    const root = createRootRoute();
    const conversation = createRoute({
      getParentRoute: () => root,
      path: "/d/$channelId",
      component: () => <DmSidebar dms={[]} activeChannelId="dm-1" />,
    });
    const overview = createRoute({
      getParentRoute: () => root,
      path: "/d",
      component: () => (
        <>
          <DmSidebar dms={[]} activeChannelId={undefined} />
          <p>Übersicht</p>
        </>
      ),
    });
    const router = createRouter({
      routeTree: root.addChildren([conversation, overview]),
      history: createMemoryHistory({ initialEntries: ["/d/dm-1"] }),
    });
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <RouterProvider router={router as never} />
      </QueryClientProvider>,
    );
    const heading = page.getByRole("link", { name: "Direktnachrichten" });
    await expect.element(heading).not.toHaveAttribute("aria-current");
    await heading.click();
    await expect.element(page.getByText("Übersicht")).toBeVisible();
    expect(router.state.location.pathname).toBe("/d");
    await expect
      .element(page.getByRole("link", { name: "Direktnachrichten" }))
      .toHaveAttribute("aria-current", "page");
  });
});
