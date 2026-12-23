// GEL-168: every member reads on the overview and in the server menu that
// strangers find the server in Entdecken, and no longer once they do not.
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { useSession } from "../auth/store.ts";
import { Greeting } from "../pages/CommunityOverview.tsx";
import type { ServerDetail } from "../servers/types.ts";
import { ChannelSidebar } from "./ChannelSidebar.tsx";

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
  created_at: "2026-12-01T00:00:00Z",
  role: "member",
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
const NOTHING_MISSED = {
  cards: [],
  hidden: 0,
  alone: false,
  messages: new Map(),
  shownMessages: new Set<string>(),
  loaded: true,
  forums: false,
};

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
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
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

it("follows whether and how strangers join, for a plain member", async () => {
  const client = new QueryClient();
  const show = (directory_join_mode: ServerDetail["directory_join_mode"]) =>
    client.setQueryData(["shown"], { ...SERVER, directory_join_mode });
  show("open");
  function Shown() {
    const { data } = useQuery<ServerDetail>({
      queryKey: ["shown"],
      enabled: false,
    });
    return data ? (
      <div className="workspace">
        <ChannelSidebar server={data} activeChannelId={undefined} />
        <main>
          <Greeting server={data} missed={NOTHING_MISSED} />
        </main>
      </div>
    ) : null;
  }
  const router = createRouter({
    routeTree: createRootRoute({ component: Shown }),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await userEvent.click(page.getByRole("heading", { name: "Wohnzimmer" }));
  const menu = page.getByRole("navigation", { name: "Menü für Wohnzimmer" });
  const overview = page.getByRole("main");
  for (const place of [menu, overview])
    await expect
      .element(place.getByText("In Entdecken gelistet · Beitritt offen"))
      .toBeVisible();

  show("request");
  for (const place of [menu, overview])
    await expect
      .element(place.getByText("In Entdecken gelistet · Beitritt auf Anfrage"))
      .toBeVisible();

  show(null);
  for (const place of [menu, overview])
    await expect
      .element(place.getByText(/In Entdecken gelistet/))
      .not.toBeInTheDocument();
  await expect.element(menu).toBeVisible();
});
