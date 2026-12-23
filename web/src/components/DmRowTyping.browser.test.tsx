import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, expect, it, describe } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import { applyTyping, pruneTyping, resetLiveStores } from "../ws/live.ts";
import { DmRow } from "./DmSidebar.tsx";
import "../index.css";

/** Jonas's row in the list, in a router. */
async function renderRow(client = new QueryClient()) {
  const root = createRootRoute({
    component: () => (
      <DmRow
        dm={{
          id: "dm-1",
          kind: "dm",
          callable: true,
          created_at: "2026-09-13T00:00:00Z",
          peer: { id: "u-jonas", name: "Jonas", avatar_url: null },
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
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

// GEL-81: the list shows who types, without the conversation being open.
describe("typing in a conversation's row", () => {
  const dots = () => document.querySelectorAll(".dm-row .typing-dots > i");
  const link = () => page.getByRole("link", { name: /Jonas/ });

  afterEach(() => {
    resetLiveStores();
    delete document.documentElement.dataset.reducedMotion;
    useSession.setState({ status: "anonymous", user: null });
  });

  it("shows the dots while the other person types, and keeps its height", async () => {
    await renderRow();
    await expect.element(link()).toBeVisible();
    expect(dots()).toHaveLength(0);
    const height = link().element().getBoundingClientRect().height;
    applyTyping("dm-2", "u-cy", true, 1_000);
    applyTyping("dm-1", "u-jonas", true, 1_000);
    await expect.element(link()).toHaveAccessibleName(/Jonas tippt…/);
    expect(dots()).toHaveLength(3);
    expect(link().element().getBoundingClientRect().height).toBe(height);
    applyTyping("dm-1", "u-jonas", false, 2_000);
    await expect.poll(() => dots().length).toBe(0);
    // Without a stop they go with the entry.
    applyTyping("dm-1", "u-jonas", true, 3_000);
    await expect.poll(() => dots().length).toBe(3);
    pruneTyping(9_001);
    await expect.poll(() => dots().length).toBe(0);
  });

  it("does not show someone the user blocks", async () => {
    useSession.setState({
      status: "authenticated",
      user: {
        id: "u-me",
        email: "ada@example.com",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
    const client = new QueryClient();
    const key = blockKeys.list("u-me", scopeGeneration());
    client.setQueryData(key, [{ id: "u-jonas" }]);
    await renderRow(client);
    applyTyping("dm-1", "u-jonas", true, 1_000);
    client.setQueryData(key, []);
    await expect.poll(() => dots().length).toBe(3);
    client.setQueryData(key, [{ id: "u-jonas" }]);
    await expect.poll(() => dots().length).toBe(0);
  });

  it.each(["dots", "pulse", "still"] as const)(
    "stands still at full opacity with reduced motion in the style %s",
    async (style) => {
      await renderRow();
      applyTyping("dm-1", "u-jonas", true, 1_000, undefined, style);
      await expect.poll(() => dots().length).toBe(3);
      const moving = () =>
        [...dots()].filter((dot) => dot.getAnimations().length > 0).length;
      expect(moving()).toBe(style === "still" ? 0 : 3);
      document.documentElement.dataset.reducedMotion = "true";
      expect(moving()).toBe(0);
      for (const dot of dots()) expect(getComputedStyle(dot).opacity).toBe("1");
    },
  );
});
