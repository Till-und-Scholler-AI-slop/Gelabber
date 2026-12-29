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
import type { ComponentType, ReactNode } from "react";
import { expect } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { ChannelSidebar } from "../components/ChannelSidebar.tsx";
import { serverKeys, useServer } from "./queries.ts";
import type { ServerDetail } from "./types.ts";

/** Lena's workspace of the server "s1" as the app draws it: the channel list
 * beside the banner over the page, both from the user's read of the server. */
export async function mountWorkspace(
  server: ServerDetail,
  Banner: ComponentType<{ server: ServerDetail }>,
  Settings?: () => ReactNode,
) {
  function Workspace() {
    const { channelId } = useParams({ strict: false });
    const { data } = useServer("s1");
    if (!data) return null;
    return (
      <div className="workspace">
        <ChannelSidebar server={data} activeChannelId={channelId} />
        <div className="workspace-main">
          <Banner server={data} />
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
          component: () => <p>Seite</p>, // i18n-ok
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
