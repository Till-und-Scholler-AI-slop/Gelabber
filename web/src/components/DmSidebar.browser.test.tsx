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
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../friends/queries.ts", () => ({
  usePendingRequests: () => ({ friends: 0, messages: 0 }),
}));
vi.mock("./UserPanel.tsx", () => ({ UserPanel: () => null }));
const mutes = vi.hoisted(() => ({}) as Record<string, string | null>);
vi.mock("../messages/notificationSettings.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationSettings.ts")
  >()),
  useChannelMute: (channelId: string) =>
    channelId in mutes ? { muted_until: mutes[channelId] ?? null } : null,
}));

import { DmRow, DmSidebar } from "./DmSidebar.tsx";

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

// GEL-195: a muted conversation says so beside the name.
describe("a muted conversation's row", () => {
  it("shows a crossed bell that says until when, on hover and to a screen reader", async () => {
    mutes["dm-1"] = null;
    const root = createRootRoute({
      component: () => (
        <DmRow
          dm={{
            id: "dm-1",
            kind: "dm",
            callable: true,
            created_at: "2026-09-13T00:00:00Z",
            peer: {
              id: "u-jonas",
              name: "Jonas",
              avatar_url: null,
              avatar_decoration: "ring",
            },
          }}
          active={false}
        />
      ),
    });
    const conversation = createRoute({
      getParentRoute: () => root,
      path: "/d/$channelId",
    });
    const router = createRouter({
      routeTree: root.addChildren([conversation]),
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <RouterProvider router={router as never} />
      </QueryClientProvider>,
    );
    await expect
      .element(page.getByRole("link", { name: /Jonas/ }))
      .toHaveAccessibleDescription("Stumm, bis du es aufhebst");
    // Their avatar's frame (GEL-335).
    expect(document.querySelector(".gel-deco-ring")).not.toBeNull();
    await userEvent.hover(document.querySelector(".row-bell")!);
    await expect
      .poll(() => document.querySelector(".ui-tooltip")?.textContent)
      .toBe("Stumm, bis du es aufhebst");
  });
});
