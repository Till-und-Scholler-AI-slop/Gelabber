// A tap on the push of a ring leads to the voice channel's page with
// `#ring` (GEL-202): with the real router, the page joins the call if the
// server knows the ring, and drops the fragment either way.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const mocks = vi.hoisted(() => ({
  answerRing: vi.fn<(channelId: string) => Promise<boolean>>(),
  answerCall: vi.fn<(id: string, accept: boolean) => Promise<boolean>>(),
  joinCall: vi.fn(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  answerRing: mocks.answerRing,
}));
vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  answerCall: mocks.answerCall,
}));
vi.mock("./joinChannel.ts", () => ({ joinCall: mocks.joinCall }));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { blockKeys } from "../blocks/queries.ts";
import { applyVoiceSnap, resetVoiceRoster } from "./roster.ts";
import { useRingLink } from "./useRingLink.ts";

beforeEach(() => {
  vi.resetAllMocks();
  resetVoiceRoster();
  useSession.setState({
    user: { id: "me", name: "Bob" } as never,
  });
});

function VoicePage() {
  useRingLink("s1", "sofa", "Sofa");
  return <main>Sofa</main>;
}

function DmPage() {
  useRingLink("d1", "d1", "Ada");
  return <main>Ada</main>;
}

async function open(at: string) {
  const client = new QueryClient();
  client.setQueryData(blockKeys.list("me", scopeGeneration()), []);
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
        component: VoicePage,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/$channelId",
        component: DmPage,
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
  await expect.element(page.getByRole("main")).toBeVisible();
  return router;
}

describe("a voice channel's address that answers a ring", () => {
  it("joins the call once the roster is known", async () => {
    mocks.answerRing.mockResolvedValue(true);
    const router = await open("/s/s1/c/sofa#ring");
    await expect.poll(() => router.state.location.href).toBe("/s/s1/c/sofa");
    await expect
      .poll(() => mocks.answerRing.mock.calls.at(0))
      .toEqual(["sofa"]);
    await mocks.answerRing.mock.results[0]!.value;
    expect(mocks.joinCall).not.toHaveBeenCalled();

    // The join asks about whoever is inside: not before that is known.
    applyVoiceSnap("s1", []);
    await expect
      .poll(() => mocks.joinCall.mock.calls)
      .toEqual([[{ serverId: "s1", channelId: "sofa", channelName: "Sofa" }]]);

    // The next ring's push, with the page open.
    await router.navigate({ href: "/s/s1/c/sofa#ring" });
    await expect.poll(() => mocks.joinCall.mock.calls).toHaveLength(2);
  });

  it("joins nothing when nobody rang", async () => {
    applyVoiceSnap("s1", []);
    mocks.answerRing.mockResolvedValue(false);
    const router = await open("/s/s1/c/sofa#ring");
    await expect.poll(() => router.state.location.href).toBe("/s/s1/c/sofa");
    await expect.poll(() => mocks.answerRing.mock.calls).toHaveLength(1);
    await mocks.answerRing.mock.results[0]!.value;
    expect(mocks.joinCall).not.toHaveBeenCalled();
  });

  it("asks for no ring without the fragment", async () => {
    applyVoiceSnap("s1", []);
    await open("/s/s1/c/sofa");
    expect(mocks.answerRing).not.toHaveBeenCalled();
  });
});

// GEL-322: the push of a call leads to its conversation the same way.
describe("a conversation's address that answers a call", () => {
  it("joins while it rings, and only opens the conversation after that", async () => {
    applyVoiceSnap("d1", []);
    mocks.answerCall.mockResolvedValue(true);
    const router = await open("/d/d1#ring");
    await expect.poll(() => router.state.location.href).toBe("/d/d1");
    await expect
      .poll(() => mocks.joinCall.mock.calls)
      .toEqual([[{ serverId: "d1", channelId: "d1", channelName: "Ada" }]]);
    expect(mocks.answerCall.mock.calls).toEqual([["d1", true]]);
    expect(mocks.answerRing).not.toHaveBeenCalled();

    mocks.answerCall.mockResolvedValue(false);
    await router.navigate({ href: "/d/d1#ring" });
    await expect.poll(() => mocks.answerCall.mock.calls).toHaveLength(2);
    await mocks.answerCall.mock.results[1]!.value;
    await expect.poll(() => router.state.location.href).toBe("/d/d1");
    expect(mocks.joinCall).toHaveBeenCalledOnce();
  });
});
