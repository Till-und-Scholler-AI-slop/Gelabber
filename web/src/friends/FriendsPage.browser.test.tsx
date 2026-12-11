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

import { validateFriendsSearch } from "./search.ts";

vi.mock("./queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./queries.ts")>()),
  useFriends: () => ({
    data: { friends: [], incoming: [], outgoing: [] },
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: () => {},
  }),
}));

import { FriendsPage } from "./FriendsPage.tsx";

/** The friends page at `address`, routed as in the app. */
async function renderAt(address: string) {
  const root = createRootRoute();
  const friends = createRoute({
    getParentRoute: () => root,
    path: "/d/friends",
    validateSearch: validateFriendsSearch,
    component: () => <FriendsPage {...friends.useSearch()} />,
  });
  const router = createRouter({
    routeTree: root.addChildren([friends]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Freunde" }))
    .toBeVisible();
  return router;
}

const addForm = () => page.getByRole("heading", { name: "Freund hinzufügen" });

describe("friends page", () => {
  it("offers to add a friend under an empty list, on the Hinzufügen tab", async () => {
    const router = await renderAt("/d/friends");
    await expect
      .element(page.getByText("Noch keine Freunde.", { exact: false }))
      .toBeVisible();
    expect(addForm().query()).toBeNull();
    await page.getByRole("button", { name: "Freund hinzufügen" }).click();
    await expect.element(addForm()).toBeVisible();
    await expect
      .element(page.getByRole("radio", { name: "Hinzufügen" }))
      .toBeChecked();
    expect(router.state.location.search).toEqual({ tab: "add" });
  });

  it("opens the tab the address names", async () => {
    await renderAt("/d/friends?tab=add");
    await expect.element(addForm()).toBeVisible();
    await expect.element(page.getByLabelText("Freundescode")).toBeVisible();
  });

  it("opens Alle for an unknown tab", async () => {
    await renderAt("/d/friends?tab=blocked");
    await expect
      .element(page.getByText("Noch keine Freunde.", { exact: false }))
      .toBeVisible();
  });
});
