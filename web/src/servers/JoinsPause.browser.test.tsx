// A pause of joins (GEL-157) in the server's workspace, with the real
// router and the app's stylesheet: the server menu's dialog sends the
// length and whether DMs pause too, the strip over the page says until
// when, "Fortsetzen" ends the pause, and a timed pause ends by the clock.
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

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { formatUntil } from "../i18n/format.ts";
import { ChannelSidebar } from "../components/ChannelSidebar.tsx";
import { JoinsPauseBanner } from "./JoinsPause.tsx";
import { serverKeys, useServer } from "./queries.ts";
import type { ServerDetail } from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";

// Lena moderates Jonas's server.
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
  name: "Wohnzimmer",
  owner_id: "jonas",
  created_at,
  role: "member",
  permissions: ["moderate_members", "send_messages"],
  member_permissions: ["send_messages"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  categories: [],
  channels: [
    {
      id: "allgemein",
      server_id: "s1",
      category_id: null,
      name: "allgemein",
      kind: "text",
      created_at,
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
      topic: null,
      content_warning: null,
    },
  ],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
  joins_pause: null,
};

/** Each write the page sent: method, path and body. */
type Write = { method: string; path: string; body: unknown };
let writes: Write[] = [];
/** What `PUT …/joins-pause` answers. */
let pauseAnswer: unknown = null;

beforeEach(() => {
  writes = [];
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at,
      locale: "de",
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      const method = init.method ?? "GET";
      const json = (body: unknown) =>
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        });
      if (path !== "/api/servers/s1/joins-pause")
        return Promise.resolve(json([]));
      writes.push({
        method,
        path,
        body: init.body ? JSON.parse(String(init.body)) : null,
      });
      return Promise.resolve(
        method === "PUT"
          ? json(pauseAnswer)
          : new Response(null, { status: 204 }),
      );
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

/** The server's workspace: the channel list beside the strip over the
 * page, both from the user's read of the server. */
async function mount(server: ServerDetail) {
  function Workspace() {
    const { channelId } = useParams({ strict: false });
    const { data } = useServer("s1");
    if (!data) return null;
    return (
      <div className="workspace">
        <ChannelSidebar server={data} activeChannelId={channelId} />
        <div className="workspace-main">
          <JoinsPauseBanner server={data} />
          <main className="workspace-content">
            <Outlet />
          </main>
        </div>
      </div>
    );
  }
  const root = createRootRoute({ component: () => <Outlet /> });
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
    component: Workspace,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/c/$channelId",
          component: () => <p>Seite</p>,
        }),
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: ["/s/s1/c/allgemein"] }),
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(
    serverKeys.detail("lena", scopeGeneration(), "s1"),
    server,
  );
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Seite")).toBeVisible();
}

const banner = () => page.getByRole("status");
const resume = () => page.getByRole("button", { name: "Fortsetzen" });

describe("pausing joins", () => {
  it("sends the length and the DMs, shows the strip, and resumes", async () => {
    const until = new Date(Date.now() + 6 * 3_600_000);
    pauseAnswer = { until: until.toISOString(), dms: true };
    await mount(SERVER);
    expect(banner().query()).toBeNull();

    // Opened as its summary opens it; the narrow test page lays the list
    // over the summary.
    document.querySelector<HTMLDetailsElement>(".server-sidebar-menu")!.open =
      true;
    await page.getByRole("button", { name: "Beitritte pausieren…" }).click();
    const dialog = page.getByRole("dialog", { name: "Beitritte pausieren" });
    await dialog.getByRole("radio", { name: "6 Stunden" }).click();
    await dialog
      .getByRole("checkbox", {
        name: "Auch neue Direktnachrichten zwischen Mitgliedern pausieren, die nicht befreundet sind",
      })
      .click();
    await dialog.getByRole("button", { name: "Pausieren" }).click();

    await expect
      .element(banner())
      .toHaveTextContent(
        `Beitritte und neue Direktnachrichten pausiert bis ${formatUntil(until.toISOString())}`,
      );
    expect(writes).toEqual([
      {
        method: "PUT",
        path: "/api/servers/s1/joins-pause",
        body: { hours: 6, dms: true },
      },
    ]);

    await resume().click();
    await expect.element(banner()).not.toBeInTheDocument();
    expect(writes.at(-1)).toEqual({
      method: "DELETE",
      path: "/api/servers/s1/joins-pause",
      body: null,
    });
  });

  it("sends no end for Bis zum Fortsetzen", async () => {
    pauseAnswer = { until: null, dms: false };
    await mount(SERVER);
    document.querySelector<HTMLDetailsElement>(".server-sidebar-menu")!.open =
      true;
    await page.getByRole("button", { name: "Beitritte pausieren…" }).click();
    const dialog = page.getByRole("dialog", { name: "Beitritte pausieren" });
    await dialog.getByRole("radio", { name: "Bis zum Fortsetzen" }).click();
    await dialog.getByRole("button", { name: "Pausieren" }).click();

    await expect
      .element(banner())
      .toHaveTextContent("Beitritte pausiert, bis du sie fortsetzt");
    expect(writes.map((write) => write.body)).toEqual([
      { hours: null, dms: false },
    ]);
  });
});

describe("the strip of a running pause", () => {
  it("shows only while a pause runs, and goes at its end by the clock", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "Date"],
      shouldAdvanceTime: true,
    });
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    await mount({
      ...SERVER,
      joins_pause: {
        until: new Date(2026, 11, 16, 19, 0).toISOString(),
        dms: false,
      },
    });
    await expect
      .element(banner())
      .toHaveTextContent("Beitritte pausiert bis 19:00 Uhr");
    await expect.element(resume()).toBeVisible();

    await vi.advanceTimersByTimeAsync(60 * 60_000);
    await expect.element(banner()).not.toBeInTheDocument();
    expect(resume().query()).toBeNull();
    expect(writes).toEqual([]);
  });
});
