// GEL-282: a conversation closed from its row's menu leaves the list at
// once, without a question, and "Rückgängig" brings it back in its place.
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

import type { DirectMessage } from "../dms/types.ts";

const fixture = vi.hoisted(() => ({
  /** "METHOD path body" of every write. */
  writes: [] as string[],
  /** What `POST /dms/{id}/close` does. */
  close: (): Promise<unknown> => Promise.resolve(undefined),
  /** What `POST /dms` answers. */
  opened: undefined as unknown,
}));

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: (path: string, options: { method?: string; body?: unknown } = {}) => {
    if (!options.method || options.method === "GET")
      return new Promise(() => {});
    fixture.writes.push(
      `${options.method} ${path}${options.body ? ` ${JSON.stringify(options.body)}` : ""}`,
    );
    if (path.endsWith("/close")) return fixture.close();
    if (path === "/dms") return Promise.resolve(fixture.opened);
    return new Promise(() => {});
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
import { DmSidebar } from "./DmSidebar.tsx";
import { clearToasts, useToasts } from "./toasts.ts";

const ME = "00000000-0000-4000-8000-0000000000e1";
const dm = (name: string, last: string, pinned_at?: string): DirectMessage => ({
  id: `d-${name}`,
  kind: "dm",
  callable: true,
  created_at: "2026-12-01T00:00:00Z",
  peer: { id: `u-${name}`, name, avatar_url: null },
  last_message: {
    id: `m-${name}`,
    author_id: `u-${name}`,
    excerpt: `von ${name}`,
    kind: "text",
    created_at: last,
  },
  ...(pinned_at ? { pinned_at } : {}),
});
const mara = dm("Mara", "2026-12-20T08:00:00Z", "2026-12-20T09:00:00Z");
const bo = dm("Bo", "2026-12-21T08:00:00Z");
const jonas = dm("Jonas", "2026-12-19T08:00:00Z");

let client: QueryClient;
const list = () => dmKeys.list(ME, scopeGeneration());
const names = () =>
  [...document.querySelectorAll(".dm-row-item .dm-row-name")].map(
    (name) => name.textContent,
  );
const toasts = () =>
  useToasts
    .getState()
    .toasts.map((toast) => [toast.message, toast.action?.label]);

function Sidebar() {
  const { channelId } = useParams({ strict: false });
  const { data } = useDms();
  return <DmSidebar dms={data ?? []} activeChannelId={channelId} />;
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

async function closeFromMenu(name: string) {
  await page.getByRole("button", { name: `Aktionen für ${name}` }).click();
  await page.getByRole("menuitem", { name: "Unterhaltung schließen" }).click();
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
  client.setQueryData(list(), [mara, bo, jonas]);
  fixture.writes = [];
  fixture.close = () => Promise.resolve(undefined);
  fixture.opened = bo;
});
afterEach(() => {
  clearToasts();
  useSession.setState({ status: "unknown", user: null });
});

describe("closing a conversation from its row", () => {
  it("marks a pinned one, which stands first", async () => {
    await mount("/d");
    await expect.poll(names).toEqual(["Mara", "Bo", "Jonas"]);
    await expect
      .element(page.getByRole("link", { name: /Mara/ }))
      .toHaveAccessibleName(/Angeheftet/);
    await expect
      .element(page.getByRole("link", { name: /Bo/ }))
      .not.toHaveAccessibleName(/Angeheftet/);
  });

  it("takes the open one out of the list, leads to the overview, and Rückgängig opens it again in its place", async () => {
    const router = await mount("/d/d-Bo");
    await closeFromMenu("Bo");
    await expect.poll(names).toEqual(["Mara", "Jonas"]);
    await expect.poll(() => router.state.location.pathname).toBe("/d");
    expect(fixture.writes).toEqual(["POST /dms/d-Bo/close"]);
    await expect
      .poll(toasts)
      .toEqual([["Unterhaltung geschlossen.", "Rückgängig"]]);

    useToasts.getState().toasts[0]?.action?.onClick();
    await expect.poll(names).toEqual(["Mara", "Bo", "Jonas"]);
    expect(fixture.writes).toEqual([
      "POST /dms/d-Bo/close",
      `POST /dms {"user_id":"u-Bo"}`,
    ]);
  });

  it("stays on another conversation when one that is not open closes", async () => {
    const router = await mount("/d/d-Mara");
    await closeFromMenu("Jonas");
    await expect.poll(names).toEqual(["Mara", "Bo"]);
    expect(router.state.location.pathname).toBe("/d/d-Mara");
  });

  it("brings the row back and says so when the server refuses", async () => {
    fixture.close = () => Promise.reject(new Error("offline"));
    await mount("/d");
    await closeFromMenu("Jonas");
    await expect
      .poll(() => toasts()[0]?.[0])
      .toMatch(/^Unterhaltung nicht geschlossen/);
    expect(names()).toEqual(["Mara", "Bo", "Jonas"]);
  });
});
