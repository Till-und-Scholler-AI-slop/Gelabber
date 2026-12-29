import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import { render } from "vitest-browser-react";

/** Mounts the DM list at `at`, below the routes it links to. */
export async function mountDmSidebar(
  Sidebar: () => ReactNode,
  client: QueryClient,
  at: string,
) {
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
