// A tap on a notification of a voice channel's chat message leads to the
// channel's page with `#chat` (GEL-511): with the real router and the voice
// page's own chat state, the chat opens and the address drops the fragment.
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useVoiceChat } from "./useVoiceChat.ts";
import { useVoiceChatLink } from "./useVoiceChatLink.ts";
import { useVoiceChatState } from "./voiceChatState.ts";

beforeEach(async () => {
  await page.viewport(1280, 800);
  localStorage.clear();
  useVoiceChatState.setState({
    open: false,
    width: null,
    panel: null,
    kino: false,
    page: null,
    asked: null,
  });
});

/** The voice channel's page as far as its chat goes, as ChannelPage.tsx
 * wires it. */
function VoicePage({ channelId }: { channelId: string }) {
  useVoiceChatLink(channelId);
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

async function mount(at: string) {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
        component: ChannelPage,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: [at] }),
  });
  await router.load();
  await render(<RouterProvider router={router} />);
  return router;
}

const chatButton = () => page.getByRole("button", { name: "Chat" });
const address = (router: Awaited<ReturnType<typeof mount>>) =>
  router.state.location.href;

describe("a voice channel's address that asks for its chat", () => {
  it("opens the chat when the app starts there", async () => {
    const router = await mount("/s/s1/c/sofa#chat");
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "true");
    await expect.poll(() => address(router)).toBe("/s/s1/c/sofa");
  });

  it("opens the chat each time the running app is led there", async () => {
    const router = await mount("/s/s1/c/allgemein");
    await expect.element(page.getByText("Verlauf")).toBeVisible();

    // As a tap through the service worker leads the app (pwa/start.ts).
    await router.navigate({ href: "/s/s1/c/sofa#chat" });
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "true");
    await expect.poll(() => address(router)).toBe("/s/s1/c/sofa");

    await userEvent.click(chatButton());
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "false");

    // Led there again while the page shows: the chat opens again.
    await router.navigate({ href: "/s/s1/c/sofa#chat" });
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "true");
    await expect.poll(() => address(router)).toBe("/s/s1/c/sofa");
  });

  it("leaves the chat closed without the fragment", async () => {
    const router = await mount("/s/s1/c/sofa");
    await expect.element(chatButton()).toHaveAttribute("aria-pressed", "false");
    expect(address(router)).toBe("/s/s1/c/sofa");
    expect(useVoiceChatState.getState().asked).toBe(null);
  });
});
