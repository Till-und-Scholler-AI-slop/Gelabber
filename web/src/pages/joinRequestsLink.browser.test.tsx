// A link to the join requests (GEL-146) for the owner of a listed server,
// whose settings show the listing form above them.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { JOIN_REQUESTS_FRAGMENT } from "../messages/notify.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";

const SERVER: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id: "s1",
  name: "Modellbau-Keller",
  owner_id: "u1",
  created_at: "2026-09-13T00:00:00Z",
  role: "owner",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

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

/** Requests to these paths wait until `answer` is called with them. */
let held: Map<string, () => void>;
const answer = async (path: string) => {
  await expect.poll(() => held.has(path)).toBe(true);
  held.get(path)?.();
};

beforeEach(async () => {
  await page.viewport(1280, 800);
  held = new Map();
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Lena", email: "lena@example.test" } as never,
  });
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  history.replaceState(null, "", location.pathname + location.search);
  vi.unstubAllGlobals();
});

async function open(hold: readonly string[] = []) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const path = new URL(String(input), location.href).pathname;
      if (hold.includes(path))
        await new Promise<void>((resolve) => held.set(path, resolve));
      return new Response(JSON.stringify(ANSWERS[path] ?? []), {
        headers: { "Content-Type": "application/json" },
      });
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
    history: createMemoryHistory({ initialEntries: ["/s/s1/settings"] }),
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
const form = () => page.getByRole("switch", { name: "Im Verzeichnis zeigen" });

it("shows the requests, not the form above them, on the open page", async () => {
  const router = await open();
  await expect.element(form()).toBeInTheDocument();
  await expect.element(accept()).not.toBeInViewport();
  // Twice: the reader may have scrolled on in between.
  for (let time = 0; time < 2; time += 1) {
    await router.navigate({
      to: "/s/$serverId/settings",
      params: { serverId: "s1" },
      hash: JOIN_REQUESTS_FRAGMENT,
    });
    await expect.element(accept()).toBeInViewport({ ratio: 1 });
    await expect
      .element(page.getByRole("heading", { name: "Beitrittsanfragen" }))
      .toHaveFocus();
    // They are a part of Verzeichnis, which the anchor row marks.
    await expect
      .element(page.getByRole("link", { name: /^Verzeichnis/ }))
      .toHaveAttribute("aria-current", "location");
    await userEvent.click(page.getByRole("link", { name: "Allgemein" }));
    await expect.element(accept()).not.toBeInViewport();
  }
});

it("stays with the requests while what is above them loads", async () => {
  history.replaceState(null, "", `#${JOIN_REQUESTS_FRAGMENT}`);
  // From a push: nothing is loaded, not even whether there is a directory.
  await open(["/api/directory", "/api/servers/s1/listing"]);
  await answer("/api/directory");
  await expect.element(accept()).toBeInViewport({ ratio: 1 });
  await expect.element(form()).not.toBeInTheDocument();
  await answer("/api/servers/s1/listing");
  await expect.element(form()).toBeInTheDocument();
  await expect.element(accept()).toBeInViewport({ ratio: 1 });
});

it("keeps what is unsaved on the page, without a question", async () => {
  const router = await open();
  const name = page.getByRole("textbox", { name: "Servername" });
  await name.fill("Modellbau am See");
  await router.navigate({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: JOIN_REQUESTS_FRAGMENT,
  });
  await expect.element(accept()).toBeInViewport({ ratio: 1 });
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  await expect.element(name).toHaveValue("Modellbau am See");
});
