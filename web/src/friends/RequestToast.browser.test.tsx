// GEL-242: a request that comes in pops up with its cue and can be accepted
// or viewed from there; one of the account's own that was accepted leads to
// where it now is. Someone blocked, and do not disturb, raise nothing.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

const sounds = vi.hoisted(() => ({ played: 0 }));
// The cue plays at once: no other window takes its turn here.
vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  oneCue: () => {
    sounds.played += 1;
    return Promise.resolve(true);
  },
}));

import { blockKeys } from "../blocks/queries.ts";
import { MessageToasts } from "../components/MessageToasts.tsx";
import "../components/ui/ui.css";
import "../index.css";
import { useMessageToasts } from "../messages/toasts.ts";
import { usePresenceMode } from "../presence/mode.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { announceRequest, type RequestNotice } from "./notices.ts";

const ada = { id: "ada", name: "Ada", username: "ada", avatar_url: null };
let fetches: { url: string; method: string }[] = [];

beforeEach(() => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  useMediaSettings.setState({ messageToasts: true, desktopNotify: false });
  useMessageToasts.setState({ toasts: [] });
  sounds.played = 0;
  fetches = [];
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    fetches.push({ url: String(input), method: init?.method ?? "GET" });
    return new Response(null, { status: 204 });
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useMessageToasts.setState({ toasts: [] });
  usePresenceMode.setState({ mode: "auto", until: null });
});

/** The popups over a page that names the path it shows; `announce` hands
 * them one notice. */
async function mount(me: string) {
  const client = new QueryClient();
  const root = createRootRoute({
    component: () => (
      <>
        <MessageToasts />
        <Outlet />
      </>
    ),
  });
  const shows = (path: string) =>
    createRoute({
      getParentRoute: () => root,
      path,
      component: () => <h1>{path}</h1>,
    });
  const router = createRouter({
    routeTree: root.addChildren([
      shows("/"),
      shows("/d/friends"),
      shows("/d/requests"),
      shows("/d/$channelId"),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  const stamp = { userId: me, generation: 0 };
  return {
    client,
    router,
    announce: (notice: RequestNotice) =>
      announceRequest(notice, {
        client,
        stamp,
        pathname: router.state.location.pathname,
        serverNow: Date.now(),
        open: () => {},
      }),
  };
}

describe("the popup of a request", () => {
  it("sounds, and accepts a friend request", async () => {
    const { announce } = await mount("lena");
    announce({ kind: "friend", event: "incoming", user: ada });
    await expect
      .element(
        page.getByText("Ada hat dir eine Freundschaftsanfrage geschickt"),
      )
      .toBeVisible();
    expect(sounds.played).toBe(1);
    await page.getByRole("button", { name: "Annehmen" }).click();
    await expect
      .poll(() => fetches)
      .toContainEqual({
        url: "/api/friends/requests/ada/accept",
        method: "POST",
      });
    await expect
      .element(page.getByRole("button", { name: "Annehmen" }))
      .not.toBeInTheDocument();
  });

  it("accepts a message request through its direct message", async () => {
    const { announce } = await mount("lena");
    announce({
      kind: "message",
      event: "incoming",
      user: ada,
      channelId: "dm-1",
    });
    const accept = page.getByRole("button", { name: "Annehmen" });
    // The buttons say what they are about.
    await expect
      .element(accept)
      .toHaveAccessibleDescription(
        "Ada hat dir eine Nachrichtenanfrage geschickt",
      );
    await accept.click();
    await expect
      .poll(() => fetches)
      .toContainEqual({ url: "/api/dms/dm-1/accept", method: "POST" });
  });

  it("leads to the conversation once the other side accepted", async () => {
    const { announce, router } = await mount("lena");
    announce({
      kind: "message",
      event: "accepted",
      user: ada,
      channelId: "dm-1",
    });
    await expect
      .element(page.getByText("Ada hat deine Nachrichtenanfrage angenommen"))
      .toBeVisible();
    // Nothing left to accept.
    expect(
      page.getByRole("button", { name: "Annehmen" }).elements(),
    ).toHaveLength(0);
    await page.getByRole("button", { name: "Ansehen" }).click();
    await expect
      .element(page.getByRole("heading", { name: "/d/$channelId" }))
      .toBeVisible();
    expect(router.state.location.pathname).toBe("/d/dm-1");
  });

  it("raises nothing for someone blocked, nor during do not disturb", async () => {
    const { announce, client } = await mount("lena");
    client.setQueryData(blockKeys.list("lena", 0), [
      { id: "ada", name: "Ada", username: "ada", avatar_url: null },
    ]);
    announce({ kind: "friend", event: "incoming", user: ada });
    usePresenceMode.setState({ mode: "dnd", until: null });
    announce({
      kind: "friend",
      event: "accepted",
      user: { id: "bo", name: "Bo", username: "bo", avatar_url: null },
    });
    expect(useMessageToasts.getState().toasts).toEqual([]);
    expect(sounds.played).toBe(0);
  });
});
