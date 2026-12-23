// A role preview in the server's workspace (GEL-110), with the real router
// and the app's stylesheet: the channel list shows what the role sees and
// no management tools, the banner names the role, and "Beenden" goes back
// to Server settings › Rollen on that role.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
  useRouterState,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ChannelSidebar } from "../components/ChannelSidebar.tsx";
import { PreviewBanner } from "./PreviewBanner.tsx";
import { endPreview, previewing, startPreview } from "./preview.ts";
import { serverKeys, useServer } from "./queries.ts";
import type { Channel, ServerDetail, ServerRole } from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";
const channel = (id: string, rest: Partial<Channel> = {}): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
  ...rest,
});
const role = (id: string, name: string, position: number): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});

// Lena owns it; #team is Moderation's.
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
  owner_id: "lena",
  created_at,
  role: "owner",
  permissions: ["administrator"],
  member_permissions: ["view_channels", "send_messages"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [
    channel("allgemein"),
    channel("team", { limited: true, role_ids: ["r-mod"] }),
  ],
  members: [
    {
      user_id: "lena",
      name: "Lena",
      username: "lena",
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: created_at,
      deactivated: false,
      bot: false,
      role: "owner",
      role_ids: [],
    },
  ],
  roles: [role("r-mod", "Moderation", 0)],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

beforeEach(() => {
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
    vi.fn(() =>
      Promise.resolve(
        new Response("[]", { headers: { "Content-Type": "application/json" } }),
      ),
    ),
  );
});

afterEach(() => {
  endPreview();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

/** The server's workspace as the app draws it: the banner over the page,
 * the channel list beside it, both from the user's read of the server. */
async function mount(server: ServerDetail) {
  function Workspace() {
    const { channelId } = useParams({ strict: false });
    const { data } = useServer("s1");
    if (!data) return null;
    return (
      <div className="workspace">
        <ChannelSidebar server={data} activeChannelId={channelId} />
        <div className="workspace-main">
          <PreviewBanner server={data} />
          <main className="workspace-content">
            <Outlet />
          </main>
        </div>
      </div>
    );
  }
  function Settings() {
    const opened = useRouterState({
      select: (s) => s.location.state.rolesEditor,
    });
    return <main>Rollen von {opened}</main>;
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
          component: () => <main>Seite</main>,
        }),
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/settings",
          component: Settings,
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
  return { router, client };
}

const channelLink = (name: string) =>
  page.getByRole("link", { name: new RegExp(`^${name}`) });

describe("a role preview in the workspace", () => {
  it("lists only what the role sees, without the owner's tools", async () => {
    startPreview({ server: "s1", roles: [] });
    await mount(SERVER);
    await expect.element(channelLink("allgemein")).toBeVisible();
    expect(channelLink("team").query()).toBeNull();

    // The server menu: a member's, with nothing to manage or leave.
    // Opened as its summary opens it; the narrow test page lays the list
    // over the summary.
    document.querySelector<HTMLDetailsElement>(".server-sidebar-menu")!.open =
      true;
    const menu = page.getByRole("navigation", { name: "Menü für Wohnzimmer" });
    await expect
      .element(menu.getByRole("link", { name: "Mitglieder" }))
      .toBeVisible();
    expect(menu.getByText("Kanal erstellen").query()).toBeNull();
    expect(menu.getByText("Leute einladen").query()).toBeNull();
    expect(menu.getByText("Servereinstellungen").query()).toBeNull();
    expect(menu.getByText("Server verlassen").query()).toBeNull();
  });

  it("names the role, and „Beenden“ goes back to it in the settings", async () => {
    startPreview({ server: "s1", roles: ["r-mod"] });
    const { router } = await mount(SERVER);
    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Vorschau als Moderation");
    await expect.element(channelLink("team")).toBeVisible();

    await page.getByRole("button", { name: "Beenden" }).click();

    await expect.element(page.getByText("Rollen von r-mod")).toBeVisible();
    expect(previewing("s1")).toBe(false);
    expect(router.state.location.pathname).toBe("/s/s1/settings");
    expect(router.state.location.hash).toBe("server-settings-rollen");
    expect(page.getByText("Vorschau als Moderation").query()).toBeNull();
  });

  it("names „Alle Mitglieder“ for none, and ends when the role goes", async () => {
    startPreview({ server: "s1", roles: [] });
    const { client } = await mount(SERVER);
    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Vorschau als Alle Mitglieder");

    startPreview({ server: "s1", roles: ["r-mod"] });
    client.setQueryData(serverKeys.detail("lena", scopeGeneration(), "s1"), {
      ...SERVER,
      roles: [],
    });
    await expect.poll(() => previewing("s1")).toBe(false);
    await expect.element(channelLink("team")).toBeVisible();
  });
});
