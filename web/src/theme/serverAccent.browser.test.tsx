import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { afterEach, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import { applyDefinition } from "./theme.ts";
import { builtinTheme } from "./presets.ts";
import { useServerAccent, useSuggestedAccent } from "./serverAccent.ts";

const own = builtinTheme("nord");
/** Each server's accent colour; "none" suggests none. */
const ACCENTS: Record<string, string | null> = {
  teal: "#3aa89f",
  rose: "#d3869b",
  none: null,
  newer: "oklch(1 0 0)",
};

/** As `SelectedServer` in WorkspaceLayout.tsx. */
function Server() {
  const { serverId } = useParams({ strict: false }) as { serverId: string };
  useSuggestedAccent(serverId, ACCENTS[serverId]);
  return <Outlet />;
}

/** As ThemeController.tsx, without an account. */
function Painted() {
  const accent = useServerAccent((s) => s.accent);
  applyDefinition(own, false, { remember: false, accent });
  return <Outlet />;
}

afterEach(() => applyDefinition(builtinTheme("dark")));

it("follows the server that is open, and no settings or direct messages (GEL-232)", async () => {
  const root = createRootRoute({ component: Painted });
  const server = createRoute({
    getParentRoute: () => root,
    path: "/s/$serverId",
    component: Server,
  });
  const page = (path: string) =>
    createRoute({ getParentRoute: () => server, path, component: () => null });
  const direct = createRoute({
    getParentRoute: () => root,
    path: "/dms",
    component: () => null,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      server.addChildren([page("/c/$channelId"), page("/settings")]),
      direct,
    ]),
    history: createMemoryHistory({ initialEntries: ["/dms"] }),
  });
  await render(<RouterProvider router={router as never} />);
  const shown = () =>
    document.documentElement.style.getPropertyValue("--lr-accent");
  for (const [path, accent] of [
    ["/dms", own.colors.accent],
    ["/s/teal/c/1", "#3aa89f"],
    ["/s/rose/c/2", "#d3869b"],
    ["/s/rose/settings", own.colors.accent],
    ["/s/rose/c/2", "#d3869b"],
    ["/s/none/c/3", own.colors.accent],
    ["/s/newer/c/4", own.colors.accent],
    ["/s/teal/c/1", "#3aa89f"],
    ["/dms", own.colors.accent],
  ] as const) {
    await router.navigate({ to: path } as never);
    await expect.poll(shown, { message: path }).toBe(accent);
  }
});
