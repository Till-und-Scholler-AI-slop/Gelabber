// GEL-146: a new join request pops up with its cue and leads to the queue;
// a server that is muted or at "nothing", and do not disturb, raise nothing.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

const heard = vi.hoisted(() => ({
  cues: 0,
  shown: [] as { title: string; body: string; path: string }[],
}));
vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  // The cue plays at once: no other window takes its turn here.
  oneCue: () => {
    heard.cues += 1;
    return Promise.resolve(true);
  },
  showMessageNotification: (message: (typeof heard.shown)[number]) => {
    heard.shown.push(message);
    return Promise.resolve("worker");
  },
}));

import { MessageToasts } from "../components/MessageToasts.tsx";
import { privacyKey } from "../messages/notificationPrivacy.ts";
import {
  settingOf,
  settingsKey,
  type NotificationSetting,
} from "../messages/notificationSettings.ts";
import { useMessageToasts } from "../messages/toasts.ts";
import { usePresenceMode } from "../presence/mode.ts";
import { serverKeys } from "../servers/queries.ts";
import { useMediaSettings } from "../voice/settings.ts";
import {
  announceDecline,
  announceJoinRequests,
  type DeclineNotice,
  type JoinNotice,
} from "./joinNotices.ts";

const stamp = { userId: "ada", generation: 0 };
const lena: JoinNotice = {
  serverId: "keller",
  count: 1,
  user: { id: "lena", name: "Lena", username: "lena", avatar_url: null },
};
let client: QueryClient;
let focused = true;

beforeEach(() => {
  focused = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
  useMediaSettings.setState({ messageToasts: true, desktopNotify: true });
  useMessageToasts.setState({ toasts: [] });
  heard.cues = 0;
  heard.shown = [];
  client = new QueryClient();
  client.setQueryData(serverKeys.list(stamp.userId, stamp.generation), [
    { id: "keller", name: "Modellbau-Keller", default_notify_level: "all" },
  ]);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useMessageToasts.setState({ toasts: [] });
  usePresenceMode.setState({ mode: "auto", until: null });
});

const context = () => ({
  client,
  stamp,
  pathname: "/",
  serverNow: Date.now(),
  open: () => {},
});
const announce = (notice: JoinNotice) =>
  announceJoinRequests(notice, context());

/** The popups over a page, and the router they lead through. */
async function showToasts() {
  const root = createRootRoute({
    component: () => (
      <>
        <MessageToasts />
        <Outlet />
      </>
    ),
  });
  const router = createRouter({
    routeTree: root.addChildren(
      ["/", "/s/$serverId/settings", "/join-requests"].map((path) =>
        createRoute({ getParentRoute: () => root, path }),
      ),
    ),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

it("pops up with its cue and leads to the queue", async () => {
  const router = await showToasts();
  announce(lena);
  await expect.element(page.getByText("Lena möchte beitreten")).toBeVisible();
  await expect.element(page.getByText("Modellbau-Keller")).toBeVisible();
  expect(heard.cues).toBe(1);
  await page.getByRole("button", { name: "Ansehen" }).click();
  await expect
    .poll(() => router.state.location.href)
    .toBe("/s/keller/settings#server-settings-beitrittsanfragen");
  expect(useMessageToasts.getState().toasts).toEqual([]);
});

it("is a system notification while the window is in the background", async () => {
  focused = false;
  const privacy = (hide_content: boolean) =>
    client.setQueryData(privacyKey(stamp), { hide_content });
  privacy(false);
  announce(lena);
  // Hidden content leaves the server's name out, as the push does.
  privacy(true);
  announce({ serverId: "keller", count: 3, user: null });
  expect(
    heard.shown.map(({ title, body, path }) => ({ title, body, path })),
  ).toEqual([
    {
      title: "Lena möchte beitreten",
      body: "Modellbau-Keller",
      path: "/s/keller/settings#server-settings-beitrittsanfragen",
    },
    {
      title: "3 neue Beitrittsanfragen",
      body: "",
      path: "/s/keller/settings#server-settings-beitrittsanfragen",
    },
  ]);
});

it("raises nothing where the server is silent, nor in do not disturb", () => {
  const silent = (change: Partial<NotificationSetting>) =>
    client.setQueryData(settingsKey(stamp), [
      { ...settingOf([], "server", "keller"), ...change },
    ]);
  silent({ muted: true });
  announce(lena);
  silent({ level: "none" });
  announce(lena);
  silent({});
  usePresenceMode.setState({ mode: "dnd", until: null });
  announce(lena);
  expect(useMessageToasts.getState().toasts).toEqual([]);
  expect(heard).toEqual({ cues: 0, shown: [] });
  // The same request, once the server speaks again.
  usePresenceMode.setState({ mode: "auto", until: null });
  announce(lena);
  expect(useMessageToasts.getState().toasts).toHaveLength(1);
});

// GEL-150: the server is none of the account's, so it has no level or mute.
const declined: DeclineNotice = {
  serverId: "verein",
  server: "Ruderverein",
  icon: null,
  retryAt: "2026-12-29T10:00:00Z",
};

it("says that a request was declined and leads to one's own requests", async () => {
  const router = await showToasts();
  announceDecline(declined, context());
  await expect
    .element(
      page.getByText(
        "Deine Beitrittsanfrage wurde nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen.",
      ),
    )
    .toBeVisible();
  await expect.element(page.getByText("Ruderverein")).toBeVisible();
  expect(heard.cues).toBe(1);
  await page.getByRole("button", { name: "Ansehen" }).click();
  await expect.poll(() => router.state.location.href).toBe("/join-requests");
});

it("keeps the server of a decline to itself with content hidden, and all of it in do not disturb", () => {
  focused = false;
  for (const hide_content of [false, true]) {
    client.setQueryData(privacyKey(stamp), { hide_content });
    announceDecline(declined, context());
  }
  usePresenceMode.setState({ mode: "dnd", until: null });
  announceDecline(declined, context());
  const title = "Deine Beitrittsanfrage wurde nicht angenommen";
  const path = "/join-requests";
  expect(
    heard.shown.map(({ title, body, path }) => ({ title, body, path })),
  ).toEqual([
    {
      title,
      body: "Ruderverein: Du kannst ab dem 29. Dezember 2026 wieder anfragen.",
      path,
    },
    { title, body: "", path },
  ]);
});
