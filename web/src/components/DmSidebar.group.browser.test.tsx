// GEL-311: a group's row in the DM list shows its name, or its members'
// names with "+n", two of them stacked and how many it has. Its menu pins
// it and leaves it after asking; it has no close.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Conversation, Group } from "../dms/types.ts";

const fixture = vi.hoisted(() => ({
  /** "METHOD path" of every write. */
  writes: [] as string[],
}));

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: (path: string, options: { method?: string } = {}) => {
    if (!options.method || options.method === "GET")
      return new Promise(() => {});
    fixture.writes.push(`${options.method} ${path}`);
    return Promise.resolve(undefined);
  },
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  usePendingRequests: () => ({ friends: 0, messages: 0 }),
}));
vi.mock("./UserPanel.tsx", () => ({ UserPanel: () => null }));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { dmKeys, useDms } from "../dms/queries.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";
import { DmSidebar } from "./DmSidebar.tsx";
import "../index.css";

const ME = "00000000-0000-4000-8000-0000000000e1";
const member = (name: string) => ({
  id: name === "Lena" ? ME : `u-${name}`,
  name,
  avatar_url: null,
  joined_at: "2026-12-20T00:00:00Z",
});
const group = (id: string, names: string[], name?: string): Group => ({
  id,
  kind: "group",
  callable: true,
  created_at: "2026-12-20T00:00:00Z",
  members: names.map(member),
  ...(name ? { name } : {}),
});
const hikers = group("g-hikers", ["Lena", "Anna", "Ben"], "Wanderfreunde");
const big = group("g-big", ["Anna", "Lena", "Ben", "Cem", "Dana", "Emil"]);
const bo: Conversation = {
  id: "d-Bo",
  kind: "dm",
  callable: true,
  created_at: "2026-12-01T00:00:00Z",
  peer: { id: "u-Bo", name: "Bo", avatar_url: null },
};

let client: QueryClient;
const list = () => dmKeys.list(ME, scopeGeneration());
const names = () =>
  [...document.querySelectorAll(".dm-row-item .dm-row-name")].map(
    (name) => name.textContent,
  );
const row = (name: string | RegExp) =>
  page.getByRole("listitem").filter({ hasText: name });

function Sidebar() {
  const { channelId } = useParams({ strict: false });
  const { data } = useDms();
  return (
    <>
      <DmSidebar dms={data ?? []} activeChannelId={channelId} />
      <ConfirmHost />
    </>
  );
}

async function mount(at: string) {
  const root = createRootRoute({ component: Outlet });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/d",
        component: Sidebar,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/$channelId",
        component: Sidebar,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: [at] }),
  });
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: ME,
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00Z",
      locale: "de",
    },
  });
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData<Conversation[]>(list(), [hikers, big, bo]);
  fixture.writes = [];
});
afterEach(() => useSession.setState({ status: "unknown", user: null }));

describe("a group's row", () => {
  it("shows its name, or up to three others and +n, never the viewer", async () => {
    await mount("/d");
    await expect
      .poll(names)
      .toEqual(["Wanderfreunde", "Anna, Ben, Cem +2", "Bo"]);
  });

  it("stacks two other members and says how many it has", async () => {
    await mount("/d");
    const avatar = row("Anna, Ben, Cem +2").getByTestId("group-avatar");
    // "6" to see, "6 Mitglieder" to hear.
    await expect.element(avatar.getByText("6 Mitglieder")).toBeInTheDocument();
    expect(
      avatar.element().querySelector(".gel-group-count [aria-hidden]")
        ?.textContent,
    ).toBe("6");
    const faces = avatar.element().querySelectorAll(".gel-avatar");
    expect([...faces].map((face) => face.textContent)).toEqual(["A", "B"]);
    // They overlap: the second sits over the first's lower right.
    const [first, second] = [...faces].map((face) =>
      face.getBoundingClientRect(),
    );
    expect(second!.left).toBeLessThan(first!.right);
    expect(second!.top).toBeLessThan(first!.bottom);
    expect(second!.left).toBeGreaterThan(first!.left);
    // A DM shows its peer's presence instead.
    expect(row("Bo").getByTestId("group-avatar").query()).toBeNull();
  });

  it("pins and leaves from its menu, and has no close", async () => {
    await mount("/d");
    await page.getByRole("link", { name: /Wanderfreunde/ }).hover();
    await page
      .getByRole("button", { name: "Aktionen für Wanderfreunde" })
      .click();
    await expect
      .element(page.getByRole("menuitem", { name: "Anheften" }))
      .toBeVisible();
    expect(
      page.getByRole("menuitem", { name: "Unterhaltung schließen" }).query(),
    ).toBeNull();
    await expect
      .element(page.getByRole("menuitem", { name: "Gruppe verlassen" }))
      .toBeVisible();
  });

  it("asks before leaving; leaving the open one leads to the overview", async () => {
    const router = await mount("/d/g-hikers");
    await page.getByRole("link", { name: /Wanderfreunde/ }).hover();
    await page
      .getByRole("button", { name: "Aktionen für Wanderfreunde" })
      .click();
    await page.getByRole("menuitem", { name: "Gruppe verlassen" }).click();
    const question = page.getByRole("alertdialog", {
      name: "„Wanderfreunde“ verlassen?",
    });
    await expect.element(question).toBeVisible();
    expect(fixture.writes).toEqual([]);
    await question.getByRole("button", { name: "Gruppe verlassen" }).click();
    await expect.poll(names).toEqual(["Anna, Ben, Cem +2", "Bo"]);
    expect(fixture.writes).toEqual(["DELETE /dms/g-hikers/members/me"]);
    await expect.poll(() => router.state.location.pathname).toBe("/d");
  });
});
