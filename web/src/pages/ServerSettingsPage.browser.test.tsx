import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { directoryKeys } from "../discover/queries.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";
import { recordSettingsOrigin } from "./settingsClose.ts";

const SERVER: ServerDetail = {
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at: "2026-09-13T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  categories: [],
  channels: [],
  members: [],
  roles: [],
};

beforeEach(() => {
  recordSettingsOrigin("/login", "/login");
  useLastChannel.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});
afterEach(() => {
  useLastChannel.setState({ byUser: {} });
  useSession.setState({ status: "anonymous", user: null });
});

it("opened without an origin, the page closes to the server's last channel", async () => {
  useLastChannel.getState().remember("u1", "s1", "c9");
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  const generation = scopeGeneration();
  client.setQueryData(serverKeys.detail("u1", generation, "s1"), SERVER);
  client.setQueryData(directoryKeys.status("u1", generation), {
    enabled: false,
    languages: [],
  });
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
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/c/$channelId",
          component: () => <p>Kanal</p>,
        }),
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: ["/s/s1/settings"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );

  await page.getByRole("button", { name: "Einstellungen schließen" }).click();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
});
