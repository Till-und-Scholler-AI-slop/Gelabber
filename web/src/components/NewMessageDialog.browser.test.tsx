import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { validateFriendsSearch } from "../friends/search.ts";

const fixture = vi.hoisted(() => ({
  directory: true,
  members: [] as { user_id: string; name: string; avatar_url: null }[],
}));

vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "me",
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: [{ id: "s1" }], isPending: false }),
  useServerDetails: () => [
    { id: "s1", name: "Spieleabend", members: fixture.members },
  ],
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: [] }),
  useOpenDm: () => ({ mutate: () => {}, isPending: false }),
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  useFriends: () => ({ data: { friends: [], incoming: [], outgoing: [] } }),
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: { enabled: fixture.directory } }),
}));

import { NewMessageDialog } from "./NewMessageDialog.tsx";

beforeEach(() => {
  fixture.directory = true;
  fixture.members = [];
});

/** The dialog open on `/d`, in a router that knows where its links lead. */
async function openDialog() {
  const onClose = vi.fn();
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/d",
        component: () => <NewMessageDialog open onClose={onClose} />,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/friends",
        validateSearch: validateFriendsSearch,
        component: () => <p>Freunde</p>,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/discover",
        component: () => <p>Entdecken</p>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/d"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("dialog", { name: "Neue Nachricht" }))
    .toBeVisible();
  return { router, onClose };
}

describe("new message with nobody to write to", () => {
  it("says so in the live region and offers the next steps after it", async () => {
    await openDialog();
    const status = page.getByRole("status");
    await expect
      .element(status)
      .toHaveTextContent(
        "Keine Personen. Schreiben kannst du Freunden und Mitgliedern deiner Server.",
      );
    // Read out is only the text, not the actions.
    expect(status.getByRole("link").query()).toBeNull();
    await expect
      .element(page.getByRole("link", { name: "Freundescode eingeben" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Server entdecken" }))
      .toBeVisible();
  });

  it("closes and opens Hinzufügen on the friends page for a friend code", async () => {
    const { router, onClose } = await openDialog();
    await page.getByRole("link", { name: "Freundescode eingeben" }).click();
    await expect.element(page.getByText("Freunde")).toBeVisible();
    expect(router.state.location.pathname).toBe("/d/friends");
    expect(router.state.location.search).toEqual({ tab: "add" });
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("closes and opens the server directory", async () => {
    const { router, onClose } = await openDialog();
    await page.getByRole("link", { name: "Server entdecken" }).click();
    await expect.element(page.getByText("Entdecken")).toBeVisible();
    expect(router.state.location.pathname).toBe("/discover");
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("offers no directory while the instance runs none", async () => {
    fixture.directory = false;
    await openDialog();
    await expect
      .element(page.getByRole("link", { name: "Freundescode eingeben" }))
      .toBeVisible();
    expect(
      page.getByRole("link", { name: "Server entdecken" }).query(),
    ).toBeNull();
  });
});

describe("new message to a server member", () => {
  it("says how many messages a request carries until it is accepted", async () => {
    fixture.members = [{ user_id: "p1", name: "Lena", avatar_url: null }];
    await openDialog();
    const option = page.getByRole("option", { name: /Lena/ });
    await expect
      .element(
        option.getByText("Nachrichtenanfrage · Spieleabend", { exact: true }),
      )
      .toBeVisible();
    const rule = option.getByText(
      "Bis zur Annahme 3 Nachrichten, nur Text ohne Links",
      { exact: true },
    );
    await expect.element(rule).toBeVisible();
    // Each line fits the dialog: none ends in "…" (GEL-261 review).
    for (const line of option
      .element()
      .querySelectorAll(".shell-picker-detail"))
      expect(line.scrollWidth, line.textContent ?? "").toBeLessThanOrEqual(
        line.clientWidth,
      );
    // Someone to write to: no next steps for an empty list.
    expect(
      page.getByRole("link", { name: "Freundescode eingeben" }).query(),
    ).toBeNull();
  });
});
