import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// The app's tokens and sheets: the card is measured as the app draws it.
import "../theme/startup.ts";
import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { directoryKeys } from "../discover/queries.ts";
import type { Message } from "../messages/types.ts";
import type { MissedCard } from "../servers/overview.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { closeInbox, useInboxView } from "../components/inboxView.ts";
import {
  JoinRequestsCard,
  MissedChannel,
  MoreChannels,
  SharedItem,
  StreamVideo,
} from "./CommunityOverview.tsx";

class Sentinel extends EventTarget {
  release = vi.fn(async () => {
    this.dispatchEvent(new Event("release"));
  });
}

const sentinels: Sentinel[] = [];
const request = vi.fn(async (type: string) => {
  void type;
  const sentinel = new Sentinel();
  sentinels.push(sentinel);
  return sentinel;
});

let stopDrawing = () => {};

/** A stream as a camera or a Live sends one. Its track is there at once;
 * its moving picture comes when `start` runs, as frames reach a tile some
 * time after its stream. */
function canvasStream(): { stream: MediaStream; start: () => void } {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 36;
  const context = canvas.getContext("2d")!;
  // 0: a frame is sent only when asked for.
  const stream = canvas.captureStream(0);
  const [track] = stream.getVideoTracks() as CanvasCaptureMediaStreamTrack[];
  let frame = 0;
  let next = 0;
  const draw = () => {
    frame += 1;
    context.fillStyle = frame % 2 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    track?.requestFrame();
    next = requestAnimationFrame(draw);
  };
  stopDrawing = () => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((each) => each.stop());
  };
  return { stream, start: draw };
}

/** A stream whose picture plays already. */
function pictureStream(): MediaStream {
  const source = canvasStream();
  source.start();
  return source.stream;
}

// GEL-152: a Live watched in the call plays on its card of the overview too.
describe("screen wake lock of a Live's card", () => {
  beforeEach(() => {
    // The page's own lock, whatever this Chromium grants a headless page.
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: { request },
    });
  });
  afterEach(() => {
    stopDrawing();
    delete (navigator as { wakeLock?: unknown }).wakeLock;
    request.mockClear();
    sentinels.length = 0;
  });

  it("keeps the screen on while someone else's Live plays, not for the own screen", async () => {
    const stream = pictureStream();
    const screen = await render(<StreamVideo stream={stream} own={false} />);
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
    expect(sentinels[0]?.release).not.toHaveBeenCalled();

    await screen.rerender(<StreamVideo stream={stream} own />);
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
    expect(request).toHaveBeenCalledOnce();
  });

  it("holds nothing while the card waits for its first frame", async () => {
    const source = canvasStream();
    const screen = await render(
      <StreamVideo stream={source.stream} own={false} />,
    );
    const video = screen.container.querySelector("video")!;
    // The card has its stream and nothing to show yet.
    await expect.poll(() => video.srcObject).toBe(source.stream);
    expect(request).not.toHaveBeenCalled();

    source.start();
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
  });

  it("lets go when the card's picture goes", async () => {
    const screen = await render(
      <StreamVideo stream={pictureStream()} own={false} />,
    );
    await expect.poll(() => request.mock.calls.length).toBe(1);
    await screen.unmount();
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
  });
});

/** A busy channel's card, one line (GEL-75), or the only card with its
 * messages; with the real router. */
async function mountMissedCard(
  messages?: Message[],
  {
    alone = messages !== undefined,
    server: marks,
  }: { alone?: boolean; server?: Partial<ServerDetail> } = {},
) {
  const channel: Channel = {
    id: "c1",
    server_id: "s1",
    category_id: null,
    name: "allgemein",
    kind: "text",
    created_at: "2026-01-01T00:00:00Z",
    limited: false,
    role_ids: [],
    user_limit: null,
    audio_quality: "standard",
    topic: null,
    content_warning: null,
  };
  const card: MissedCard = {
    channel,
    unread: 42,
    mentioned: false,
    latest: 42,
    readOrder: 0,
    busy: true,
  };
  const server = {
    id: "s1",
    emoji: [],
    channels: [channel],
    ...marks,
  } as unknown as ServerDetail;
  return mountInRouter(() => (
    <MissedChannel
      server={server}
      card={card}
      messages={messages}
      alone={alone}
      reply={null}
      members={[]}
      roles={[]}
    />
  ));
}

async function mountInRouter(component: () => ReactNode) {
  const root = createRootRoute({ component });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

// GEL-146: requests to join show without opening the settings.
describe("the join requests card", () => {
  afterEach(() => useSession.setState({ status: "anonymous", user: null }));

  it("leads to the queue while requests wait, and is gone after", async () => {
    useSession.setState({
      status: "authenticated",
      user: { id: "ada", name: "Ada", email: "ada@example.test" } as never,
    });
    const client = new QueryClient();
    const count = directoryKeys.requestCount("ada", scopeGeneration(), "s1");
    client.setQueryData(count, 2);
    const server = {
      id: "s1",
      role: "member",
      permissions: ["moderate_members"],
    } as unknown as ServerDetail;
    const root = createRootRoute();
    const router = createRouter({
      routeTree: root.addChildren([
        createRoute({
          getParentRoute: () => root,
          path: "/s/$serverId",
          component: () => <JoinRequestsCard server={server} />,
        }),
        createRoute({
          getParentRoute: () => root,
          path: "/s/$serverId/settings",
        }),
      ]),
      history: createMemoryHistory({ initialEntries: ["/s/s1"] }),
    });
    await render(
      <QueryClientProvider client={client}>
        <RouterProvider router={router as never} />
      </QueryClientProvider>,
    );
    const card = page.getByRole("region", { name: "Beitrittsanfragen" });
    await expect
      .element(card.getByText("2 Personen möchten beitreten"))
      .toBeVisible();
    await expect
      .element(card.getByRole("link", { name: "Ansehen" }))
      .toHaveAttribute(
        "href",
        "/s/s1/settings#server-settings-beitrittsanfragen",
      );
    client.setQueryData(count, 0);
    await expect.element(card).not.toBeInTheDocument();
  });
});

// GEL-250: the card's read button says what the rest of the app says.
describe("a missed channel's card", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("names its read button as the chat does", async () => {
    await mountMissedCard();
    await expect
      .element(page.getByRole("button", { name: "Als gelesen markieren" }))
      .toBeVisible();
  });

  it("keeps to the card at phone width, the read button its check alone", async () => {
    await page.viewport(360, 800);
    const screen = await mountMissedCard();
    const button = page.getByRole("button", { name: "Als gelesen markieren" });
    await expect.element(button).toBeVisible();
    const card = screen.container.querySelector<HTMLElement>(".overview-card")!;
    const head = card.querySelector<HTMLElement>(".overview-card__head")!;
    const name = card.querySelector<HTMLElement>(".overview-card__name")!;
    expect(card.scrollWidth).toBeLessThanOrEqual(card.clientWidth);
    expect(head.scrollWidth).toBeLessThanOrEqual(head.clientWidth);
    // The channel keeps more than its icon beside the count and buttons.
    expect(name.getBoundingClientRect().width).toBeGreaterThan(40);
    await expect
      .element(page.getByRole("link", { name: "Öffnen" }))
      .toBeVisible();
    await expect
      .element(button)
      .toHaveAttribute("title", "Als gelesen markieren");
    await expect
      .element(page.getByText("Als gelesen markieren", { exact: true }))
      .not.toBeVisible();
  });

  // GEL-264
  it("says that the messages are hidden before a content warning is confirmed", async () => {
    await mountMissedCard(undefined, {
      server: {
        channels: [{ id: "c1", content_warning: "spoiler" }],
        channel_notices: ["c1"],
      } as Partial<ServerDetail>,
    });
    await expect
      .element(
        page.getByText("Wird erst angezeigt, wenn du den Kanal öffnest."),
      )
      .toBeVisible();
  });

  it("opens a text file whole, outside any conversation (GEL-128)", async () => {
    vi.stubGlobal("fetch", async () => new Response("eins\nzwei"));
    await mountMissedCard([
      {
        id: "m1",
        channel_id: "c1",
        author: { id: "u2", name: "Bea", avatar_url: null },
        content: "",
        created_at: "2026-11-27T08:00:00.000Z",
        edited_at: null,
        attachments: [
          { id: "a1", filename: "a.txt", content_type: "text/plain", size: 9 },
        ],
        reactions: [],
        mentions: [],
        mention_everyone: false,
        revision: 1,
      },
    ]);
    await page.getByRole("button", { name: "Öffnen: a.txt" }).click();
    const dialog = page.getByRole("dialog", { name: "a.txt" });
    await expect.element(dialog).toBeVisible();
    expect(dialog.element().textContent).toContain("eins\nzwei");
  });

  // GEL-292: also where a narrow card cuts the name short.
  it("labels a bot's message, on a card and on a busy channel's line", async () => {
    await page.viewport(360, 800);
    const name = "Der Bote aus dem Rechenzentrum, der alles weitersagt";
    const message: Message = {
      id: "m1",
      channel_id: "c1",
      author: { id: "relay", name, avatar_url: null, bot: true },
      content: "Gebaut",
      created_at: "2026-11-27T08:00:00.000Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
      revision: 1,
    };
    const card = await mountMissedCard([message]);
    const label = page.getByText("Bot", { exact: true });
    await expect.element(label).toBeVisible();
    const top = card.container.querySelector(".overview-message__top")!;
    expect(label.element().getBoundingClientRect().right).toBeLessThanOrEqual(
      top.getBoundingClientRect().right,
    );
    await card.unmount();

    await page.viewport(1280, 800);
    const line = await mountMissedCard([message], { alone: false });
    await expect.element(label).toBeVisible();
    expect(
      line.container.querySelector(".overview-card__preview")!.textContent,
    ).toBe(`${name}Bot: Gebaut`);
  });

  it("labels a bot's shared file", async () => {
    await mountInRouter(() => (
      <SharedItem
        server={{ id: "s1", channels: [] } as unknown as ServerDetail}
        file={{
          id: "a1",
          filename: "bericht.pdf",
          content_type: "application/pdf",
          size: 9,
          message_id: "m1",
          channel_id: "c1",
          author: { id: "relay", name: "Relay", avatar_url: null, bot: true },
          created_at: "2026-11-27T08:00:00.000Z",
        }}
        channel={null}
      />
    ));
    await expect
      .element(page.getByRole("button", { name: /Relay Bot/ }))
      .toBeVisible();
  });

  it("shows the read button's words where there is room", async () => {
    await page.viewport(1280, 800);
    await mountMissedCard();
    await expect
      .element(page.getByText("Als gelesen markieren", { exact: true }))
      .toBeVisible();
  });
});

// GEL-221: the channels past the cards are a way into the inbox.
describe("the overview's further unread channels", () => {
  it("open the inbox's unread tab, kept to this server", async () => {
    await render(<MoreChannels serverId="s1" count={4} />);
    await page.getByRole("button", { name: "4 weitere Kanäle" }).click();
    expect(useInboxView.getState().view).toEqual({
      tab: "unread",
      serverId: "s1",
    });
    closeInbox();
  });
});
