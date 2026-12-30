// The notices that come in account frames: each plays the message cue, but
// not on a phone or while deafened, and its system notification leads on.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "vitest-browser-react";

const heard = vi.hoisted(() => ({
  cue: vi.fn(),
  show: vi.fn(),
  listeners: new Set<(frame: never) => void>(),
}));
vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  oneCue: heard.cue,
  showMessageNotification: heard.show,
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => ({
    onAccount: (listener: (frame: never) => void) => {
      heard.listeners.add(listener);
      return () => heard.listeners.delete(listener);
    },
  }),
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { fakeUser } from "../auth/user.testing.ts";
import { useJoinNoticeBridge } from "../discover/joinNotices.ts";
import { useEventNoticeBridge } from "../events/notices.ts";
import { useRequestNoticeBridge } from "../friends/notices.ts";
import { announceOperatorMessage } from "../operatorMessages/notices.ts";
import { useInstallation } from "../pwa/install.ts";
import { fakeServer } from "../servers/fixtures.testing.ts";
import { serverKeys } from "../servers/queries.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useReactionNoticeBridge } from "./reactionNotices.ts";
import { useMessageToasts } from "./toasts.ts";

const ada = { id: "ada", name: "Ada", username: "ada", avatar_url: null };
let client: QueryClient;
let focused: boolean;

const send = (frame: object) => {
  for (const listener of heard.listeners) listener(frame as never);
};
const at = () => new Date().toISOString();
const NOTICES: Array<[name: string, come: () => void]> = [
  ["a friend request", () => send({ op: "fr", n: { k: "incoming", u: ada } })],
  ["a join request", () => send({ op: "jq", s: "s1", w: { n: 1, u: ada } })],
  [
    "a declined join request",
    () => send({ op: "jd", s: "s9", n: "Verein", i: null, u: at() }),
  ],
  [
    "news of an event",
    () =>
      send({
        op: "ev",
        n: {
          id: "n1",
          k: "started",
          event: "e1",
          server: "s1",
          channel: "v1",
          title: "Spieleabend",
          server_name: "Runde",
          voice: "Sofa",
          starts_at: at(),
          at: at(),
        },
      }),
  ],
  [
    "a reaction",
    () =>
      send({
        op: "rx",
        message: "m1",
        channel: "dm1",
        emoji: "👍",
        from: ada,
        others: 0,
        excerpt: "hallo",
        at: at(),
      }),
  ],
  [
    "an official message",
    () =>
      announceOperatorMessage(
        { id: "o1", content: "Wartung", created_at: at() },
        {
          client,
          stamp: { userId: "me", generation: scopeGeneration() },
          instance: "gelabber.example",
          viewing: false,
          serverNow: Date.now(),
          open: () => {},
        },
      ),
  ],
];

function Bridges() {
  useRequestNoticeBridge();
  useJoinNoticeBridge();
  useEventNoticeBridge();
  useReactionNoticeBridge();
  return null;
}

async function openAt(path: string) {
  const root = createRootRoute({ component: Bridges });
  const router = createRouter({
    routeTree: root.addChildren(
      ["/", "/d/friends", "/join-requests"].map((to) =>
        createRoute({ getParentRoute: () => root, path: to }),
      ),
    ),
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await vi.waitFor(() => expect(heard.listeners.size).toBe(4));
  return router;
}

beforeEach(() => {
  focused = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
  heard.cue.mockReset();
  heard.show.mockReset().mockResolvedValue("worker");
  useSession.setState({ status: "authenticated", user: fakeUser("me", "Ich") });
  useMediaSettings.setState({
    messageToasts: true,
    desktopNotify: true,
    pushKinds: ["server", "dm", "request", "voice"],
    soundKinds: ["server", "dm", "request", "voice"],
  });
  client = new QueryClient();
  client.setQueryData(serverKeys.list("me", scopeGeneration()), [
    fakeServer({ id: "s1", name: "Runde", owner_id: "me" }),
  ]);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useInstallation.setState({ mobile: false });
  useVoice.setState({ deafened: false });
  useMessageToasts.setState({ toasts: [] });
  useSession.setState({ status: "anonymous", user: null });
});

describe.each(NOTICES)("%s", (_name, come) => {
  it("pops up with the cue in front of the page", async () => {
    await openAt("/");
    come();
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    expect(heard.show).not.toHaveBeenCalled();
    expect(heard.cue).toHaveBeenCalledOnce();
    expect(heard.cue).toHaveBeenCalledWith("me", expect.any(Function));
  });

  it("in the background plays the cue where its notification showed", async () => {
    focused = false;
    await openAt("/");
    come();
    expect(heard.show).toHaveBeenCalledOnce();
    await vi.waitFor(() => expect(heard.cue).toHaveBeenCalledOnce());
    // Another window showed it, and plays the cue.
    heard.show.mockResolvedValue("none");
    come();
    await heard.show.mock.results[1]!.value;
    await Promise.resolve();
    expect(heard.cue).toHaveBeenCalledOnce();
  });

  it.each([
    ["on a phone", () => useInstallation.setState({ mobile: true })],
    ["while deafened", () => useVoice.setState({ deafened: true })],
  ])("is silent %s", async (_where, quiet) => {
    quiet();
    await openAt("/");
    come();
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    focused = false;
    come();
    expect(heard.show).toHaveBeenCalledOnce();
    await heard.show.mock.results[0]!.value;
    await Promise.resolve();
    expect(heard.cue).not.toHaveBeenCalled();
  });
});

describe("the notices of friend and join requests", () => {
  it("is announced only when the frame carries it", async () => {
    await openAt("/");
    send({ op: "fr" });
    send({ op: "mr" });
    send({ op: "jq", s: "s1" });
    expect(useMessageToasts.getState().toasts).toEqual([]);
  });

  it.each([
    ["/d/friends", NOTICES[0]![1]],
    ["/join-requests", NOTICES[2]![1]],
  ])("lead to %s, and stay away while it is in front", async (path, come) => {
    const router = await openAt("/");
    focused = false;
    come();
    heard.show.mock.calls[0]![1]();
    await vi.waitFor(() => expect(router.state.location.pathname).toBe(path));
    await vi.waitFor(() => {
      focused = true;
      useMessageToasts.setState({ toasts: [] });
      come();
      expect(useMessageToasts.getState().toasts).toEqual([]);
    });
  });

  it("go nowhere once another account is signed in", async () => {
    const router = await openAt("/");
    focused = false;
    NOTICES[0]![1]();
    useSession.setState({ user: fakeUser("other", "Andere") });
    heard.show.mock.calls[0]![1]();
    expect(router.state.location.pathname).toBe("/");
  });
});
