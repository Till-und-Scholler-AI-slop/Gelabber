// The shell around the channels, as routes.tsx mounts it: what a channel
// switch draws again (GEL-1040), and what has to follow the address all the
// same.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

/** How often each part has been drawn, by a child it always draws. */
const draws = vi.hoisted(() => ({ rail: 0, channels: 0, members: 0 }));
vi.mock("../components/ServerDialogs.tsx", async (original) => ({
  ...(await original<typeof import("../components/ServerDialogs.tsx")>()),
  AddServerDialog: () => {
    draws.rail++;
    return null;
  },
}));
vi.mock("../components/UserPanel.tsx", () => ({
  UserPanel: () => {
    draws.channels++;
    return null;
  },
}));
vi.mock("../components/SidebarEdge.tsx", async (original) => {
  const real = await original<typeof import("../components/SidebarEdge.tsx")>();
  return {
    ...real,
    SidebarEdge: (props: Parameters<typeof real.SidebarEdge>[0]) => {
      if (props.side === "members") draws.members++;
      return <real.SidebarEdge {...props} />;
    },
  };
});
vi.mock("../components/MessagePane.tsx", () => ({
  MessagePane: ({ channelName }: { channelName: string }) => (
    <p>Nachrichten in {channelName}</p>
  ),
}));

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { signIn } from "../auth/session.testing.ts";
import { useSession } from "../auth/store.ts";
import { useUnreadIndicators } from "../messages/unreadIndicators.ts";
import {
  fakeChannel,
  fakeMember,
  fakeRole,
  fakeServer,
  fakeServerDetail,
} from "../servers/fixtures.testing.ts";
import { serverKeys } from "../servers/queries.ts";
import { ChannelPage } from "./ChannelPage.tsx";
import { WorkspaceLayout } from "./WorkspaceLayout.tsx";

// More channels than the list has room for.
const names = Array.from({ length: 40 }, (_, n) => `kanal-${n}`);
const base = {
  id: "s1",
  name: "Spieleabend",
  owner_id: "jonas",
  permissions: ["view_channels" as const],
  member_permissions: ["view_channels" as const],
};
const server = fakeServerDetail({
  ...base,
  roles: [fakeRole("r-mod", "Moderation", { position: 0 })],
  members: [
    fakeMember("lena", "Lena", { role_ids: ["r-mod"] }),
    fakeMember("jonas", "Jonas", { role: "owner" }),
    fakeMember("tom", "Tom"),
  ],
  channels: [
    ...names.map((id) => fakeChannel(id)),
    fakeChannel("team", { limited: true, role_ids: ["r-mod"] }),
  ],
});

beforeEach(() => {
  signIn("lena", "Lena");
  // The list's own utility class, which no build makes for the tests: its
  // rows lie in it.
  const relative = document.createElement("style");
  relative.textContent = ".relative { position: relative }";
  document.head.append(relative);
  onTestFinished(() => relative.remove());
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise<Response>(() => {})),
  );
});
afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

async function open(path: string, width = 1280) {
  await page.viewport(width, 700);
  function Root() {
    useUnreadIndicators();
    return (
      <div style={{ height: "100vh" }}>
        <Outlet />
      </div>
    );
  }
  const root = createRootRoute({ component: Root });
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
    component: WorkspaceLayout,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId",
          component: () => <p>Alles Neue</p>,
        }),
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/c/$channelId",
          component: ChannelPage,
        }),
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity, retry: false } },
  });
  const generation = scopeGeneration();
  client.setQueryData(serverKeys.list("lena", generation), [fakeServer(base)]);
  client.setQueryData(serverKeys.detail("lena", generation, "s1"), server);
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

const list = () => page.getByRole("complementary", { name: "Kanäle" });
const link = (name: string) => list().getByRole("link", { name, exact: true });
/** What the list marks as the open page. */
const marked = () =>
  [...document.querySelectorAll('.channel-sidebar [aria-current="page"]')].map(
    (element) => element.textContent,
  );
const shows = (name: string) =>
  expect.element(page.getByText(`Nachrichten in ${name}`)).toBeVisible();

it("draws the rail and the members no more on a switch between open channels", async () => {
  await open("/s/s1/c/kanal-0");
  await shows("kanal-0");
  await expect.element(page.getByText("Tom")).toBeVisible();
  await link("kanal-1").click();
  await shows("kanal-1");
  // Each part is counted.
  expect(Math.min(...Object.values(draws))).toBeGreaterThan(0);
  Object.assign(draws, { rail: 0, channels: 0, members: 0 });
  await link("kanal-2").click();
  await shows("kanal-2");
  await expect.poll(marked).toEqual(["kanal-2"]);
  // The channel list draws for its mark alone.
  expect(draws).toEqual({ rail: 0, channels: 1, members: 0 });
});

it("marks the open page through clicks, back and forward, and names it", async () => {
  const router = await open("/s/s1/c/kanal-3");
  await shows("kanal-3");
  expect(marked()).toEqual(["kanal-3"]);
  await link("kanal-5").click();
  await shows("kanal-5");
  await expect.poll(marked).toEqual(["kanal-5"]);
  expect(document.title).toContain("kanal-5");
  router.history.back();
  await shows("kanal-3");
  await expect.poll(marked).toEqual(["kanal-3"]);
  expect(document.title).toContain("kanal-3");
  router.history.forward();
  await shows("kanal-5");
  await expect.poll(marked).toEqual(["kanal-5"]);
  await list().getByRole("link", { name: "Übersicht" }).click();
  await expect.element(page.getByText("Alles Neue")).toBeVisible();
  await expect.poll(marked).toEqual(["Übersicht"]);
  router.history.back();
  await expect.poll(marked).toEqual(["kanal-5"]);
});

it("keeps the list's place and the focus on the channel picked", async () => {
  await open("/s/s1/c/kanal-0");
  await shows("kanal-0");
  const scroller = document.querySelector(".sidebar-list-scroll")!;
  scroller.scrollTop = 400;
  await expect.element(link("kanal-15")).toBeVisible();
  const top = scroller.scrollTop;
  expect(top).toBeGreaterThan(0);
  await link("kanal-15").click();
  await shows("kanal-15");
  await expect.poll(marked).toEqual(["kanal-15"]);
  expect(document.activeElement).toBe(link("kanal-15").element());
  expect(scroller.scrollTop).toBe(top);
});

it("shows who sees a limited channel, and everyone again after it", async () => {
  const router = await open("/s/s1/c/kanal-0");
  await expect.element(page.getByText("Tom")).toBeVisible();
  await router.navigate({ to: "/s/s1/c/team" } as never);
  await shows("team");
  await expect.element(page.getByText("Zugriff: Moderation")).toBeVisible();
  await expect.poll(() => page.getByText("Tom").query()).toBeNull();
  await router.navigate({ to: "/s/s1/c/kanal-1" } as never);
  await expect.element(page.getByText("Tom")).toBeVisible();
  expect(page.getByText("Zugriff: Moderation").query()).toBeNull();
});

it("closes the channel list on a phone when a channel is picked, and back opens it", async () => {
  const router = await open("/s/s1/c/kanal-0", 390);
  await shows("kanal-0");
  const trigger = document.querySelector<HTMLElement>(
    ".workspace-navigation-trigger",
  )!;
  await userEvent.click(trigger);
  await expect.element(link("kanal-2")).toBeVisible();
  await link("kanal-2").click();
  await shows("kanal-2");
  await expect.poll(() => trigger.getAttribute("aria-expanded")).toBe("false");
  router.history.back();
  await expect.poll(() => trigger.getAttribute("aria-expanded")).toBe("true");
  await expect.element(link("kanal-0")).toBeVisible();
  await expect.poll(marked).toEqual(["kanal-0"]);
});
