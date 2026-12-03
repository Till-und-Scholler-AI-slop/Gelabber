// Which conversation the page reports as in front (GEL-125), with the real
// router and the voice page's own chat state: the server spares a mentioned
// user the push for the conversation it is told about.
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const gateway = vi.hoisted(() => ({
  setShowing: vi.fn<(channelId: string | null) => void>(),
  setInFront: vi.fn<(inFront: boolean) => void>(),
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => gateway,
}));

import { usePageFocusReport } from "./usePageFocusReport.ts";
import { useVoiceChat } from "./useVoiceChat.ts";
import { useVoiceChatState } from "./voiceChatState.ts";

beforeEach(async () => {
  await page.viewport(1280, 800);
  localStorage.clear();
  gateway.setShowing.mockClear();
  useVoiceChatState.setState({
    open: false,
    width: null,
    panel: null,
    kino: false,
    page: null,
    asked: null,
    preview: null,
  });
});

/** The voice channel's page as far as its chat goes: open or closed. */
function VoicePage({ channelId }: { channelId: string }) {
  const chat = useVoiceChat(channelId, false);
  return (
    <button
      type="button"
      aria-pressed={chat.shown}
      onClick={() => chat.setShown(!chat.shown)}
    >
      Chat
    </button>
  );
}

/** "sofa" is the server's voice channel, everything else a text channel. */
function ChannelPage() {
  const { channelId } = useParams({ strict: false });
  return channelId === "sofa" ? (
    <VoicePage channelId={channelId} />
  ) : (
    <main>Verlauf</main>
  );
}

function Shell() {
  usePageFocusReport("u1");
  return <Outlet />;
}

async function mount(channelId: string) {
  const root = createRootRoute({ component: Shell });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
        component: ChannelPage,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: [`/s/s1/c/${channelId}`] }),
  });
  await router.load();
  await render(<RouterProvider router={router} />);
  return router;
}

/** What the gateway was last told the page shows. */
const showing = () => gateway.setShowing.mock.lastCall?.[0];
const chatButton = () => page.getByRole("button", { name: "Chat" });

describe("the conversation the page reports as in front", () => {
  it("is the text channel on the page", async () => {
    await mount("allgemein");
    await expect.element(page.getByText("Verlauf")).toBeVisible();
    await expect.poll(showing).toBe("allgemein");
  });

  it("is none on a voice channel's stage, and the channel once its chat is open", async () => {
    const router = await mount("allgemein");
    await expect.poll(showing).toBe("allgemein");

    await router.navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: "s1", channelId: "sofa" },
    });
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "false");
    await expect.poll(showing).toBe(null);

    await userEvent.click(chatButton());
    await expect.poll(showing).toBe("sofa");

    await userEvent.click(chatButton());
    await expect.poll(showing).toBe(null);
  });
});
