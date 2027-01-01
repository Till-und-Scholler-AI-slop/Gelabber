// A link to the join requests (GEL-146) for the owner of a listed server.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { JOIN_REQUESTS_FRAGMENT } from "../messages/notify.ts";
import { serverKeys } from "../servers/queries.ts";
import { serverSettingsHash } from "./serverSettingsPages.ts";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";

const SERVER = fakeServerDetail({
  id: "s1",
  name: "Modellbau-Keller",
  owner_id: "u1",
  created_at: "2026-09-13T00:00:00Z",
  role: "owner",
  permissions: [],
});

const ANSWERS: Record<string, unknown> = {
  "/api/servers/s1/audit": { entries: [], next: null },
  "/api/servers/s1/flags": { total: 0, flags: [] },
  "/api/directory": {
    enabled: true,
    languages: [{ code: "de", name: "Deutsch", listings: 1 }],
    topics: [{ key: "gaming", listings: 1 }],
  },
  "/api/servers/s1/listing": {
    listed: true,
    description: "Wir bauen Modelle.",
    language: "de",
    topic: "gaming",
    join_mode: "request",
    delisted: false,
    delisting: null,
    listed_at: "2026-11-11T10:00:00Z",
    tag: null,
    tag_emoji: null,
  },
  "/api/servers/s1/join-requests": ["Kai", "Mia"].map((name) => ({
    user_id: name,
    name,
    avatar_url: null,
    message: "",
    created_at: "2026-12-22T08:00:00Z",
  })),
  "/api/servers/s1/safety": {
    mention_limit: null,
    blocked_name_words: [],
    wait_minutes: null,
    min_account_age_days: null,
    flagged_members: [],
  },
};

beforeEach(async () => {
  await page.viewport(1280, 800);
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Lena", email: "lena@example.test" } as never,
  });
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

/** The settings at `hash`; requests to the paths of `hold` stay open. */
async function open(hold: readonly string[] = [], hash = "") {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const path = new URL(String(input), location.href).pathname;
      if (hold.includes(path)) await new Promise(() => undefined);
      return Response.json(ANSWERS[path] ?? []);
    }),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(serverKeys.detail("u1", scopeGeneration(), "s1"), SERVER);
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/settings",
          component: ServerSettingsPage,
        }),
      ]),
    ]),
    history: createMemoryHistory({
      initialEntries: [`/s/s1/settings${hash && `#${hash}`}`],
    }),
  });
  await render(
    <QueryClientProvider client={client}>
      <div style={{ display: "flex", height: 800 }}>
        <RouterProvider router={router as never} />
      </div>
      <ConfirmHost />
    </QueryClientProvider>,
  );
  return router;
}

const accept = () => page.getByRole("button", { name: "Annehmen" }).first();

it("shows the requests, each time it is followed", async () => {
  const router = await open();
  for (let time = 0; time < 2; time += 1) {
    await router.navigate({
      to: "/s/$serverId/settings",
      params: { serverId: "s1" },
      hash: JOIN_REQUESTS_FRAGMENT,
    });
    await expect.element(accept()).toBeInViewport({ ratio: 1 });
    await expect
      .element(page.getByRole("heading", { name: "Offen", level: 1 }))
      .toHaveFocus();
    await router.navigate({
      to: "/s/$serverId/settings",
      params: { serverId: "s1" },
      hash: serverSettingsHash("statistik"),
    });
    await expect.element(accept()).not.toBeInTheDocument();
  }
});

it("shows them from a push, before it is known whether there is a directory", async () => {
  await open(["/api/directory"], JOIN_REQUESTS_FRAGMENT);
  await expect.element(accept()).toBeInViewport({ ratio: 1 });
});

it("keeps what is unsaved on the page, without a question", async () => {
  const router = await open([], serverSettingsHash("auftritt"));
  const name = page.getByRole("textbox", { name: "Servername" });
  await name.fill("Modellbau am See");
  await router.navigate({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: JOIN_REQUESTS_FRAGMENT,
  });
  await expect.element(accept()).toBeInViewport({ ratio: 1 });
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  await router.navigate({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: serverSettingsHash("auftritt"),
  });
  await expect.element(name).toHaveValue("Modellbau am See");
});
