import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { MessageToast } from "../messages/toasts.ts";
import type { Ring } from "../voice/ring.ts";

const shown = vi.hoisted(() => ({
  toasts: [] as MessageToast[],
  rings: [] as Ring[],
}));
vi.mock("../voice/ring.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/ring.ts")>()),
  useRings: (select: (state: unknown) => unknown) =>
    select({ rings: shown.rings, answer: () => {} }),
}));
vi.mock("../messages/toasts.ts", () => ({
  useMessageToasts: (select: (state: unknown) => unknown) =>
    select({
      toasts: shown.toasts,
      dismiss: () => {},
      hold: () => {},
      release: () => {},
    }),
}));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => () => {} }));
const call = vi.hoisted(() => ({
  state: {
    status: "idle",
    serverId: null as string | null,
    channelId: null as string | null,
  },
}));
vi.mock("../voice/session.ts", () => ({
  useVoice: (select: (state: unknown) => unknown) => select(call.state),
  joinVoice: () => {},
  toggleSourceWatch: () => {},
}));

import { MessageToasts } from "./MessageToasts.tsx";

const base: MessageToast = {
  id: 1,
  channelId: "lounge",
  serverId: "srv",
  dm: false,
  channelLabel: "Runde",
  author: "Ada",
  authorAvatar: null,
  mentioned: false,
  preview: "Ada ist live in Lounge.",
  count: 1,
  at: 0,
};

describe("message toasts", () => {
  it("a Live: the name once, the on-air tag and a way to watch", () => {
    shown.toasts = [{ ...base, live: { userId: "ada", voice: "Lounge" } }];
    const html = renderToStaticMarkup(<MessageToasts />);
    const text = html.replace(/<[^>]+>/g, "");
    expect(text.match(/Ada/g)).toHaveLength(1);
    expect(html).toContain("<b>Live</b> in Lounge");
    expect(html).toMatch(/<button[^>]*>Zuschauen<\/button>/);
    expect(html).toContain(
      'aria-label="Öffnen: Runde, Ada ist live in Lounge."',
    );
  });

  it("in another call the button only goes to the channel", () => {
    shown.toasts = [{ ...base, live: { userId: "ada", voice: "Lounge" } }];
    call.state = { status: "joined", serverId: "srv", channelId: "sofa" };
    expect(renderToStaticMarkup(<MessageToasts />)).toMatch(
      /<button[^>]*>Zum Kanal<\/button>/,
    );
    // In that call it watches.
    call.state = { status: "joined", serverId: "srv", channelId: "lounge" };
    expect(renderToStaticMarkup(<MessageToasts />)).toMatch(
      /<button[^>]*>Zuschauen<\/button>/,
    );
    call.state = { status: "idle", serverId: null, channelId: null };
  });

  it("a message has no watch button", () => {
    shown.toasts = [{ ...base, preview: "Hallo" }];
    const html = renderToStaticMarkup(<MessageToasts />);
    expect(html).not.toContain("Zuschauen");
    expect(html).toContain("Hallo");
  });

  // GEL-217: in the colours of a message that mentions me in the chat.
  it("marks only a popup that mentions me for the mention colours", () => {
    shown.toasts = [
      { ...base, id: 1, preview: "Hallo" },
      { ...base, id: 2, channelId: "sofa", mentioned: true, preview: "Du?" },
    ];
    const cards = renderToStaticMarkup(<MessageToasts />).match(
      /<div[^>]*class="ui-message-toast"[^>]*>/g,
    );
    expect(cards).toHaveLength(2);
    expect(cards![0]).not.toContain("data-mentioned");
    expect(cards![1]).toContain('data-mentioned=""');
  });

  it("leaves a preview over a stage to that stage (GEL-211)", () => {
    shown.toasts = [
      { ...base, id: 1, preview: "Hallo" },
      { ...base, id: 2, channelId: "sofa", stage: true, preview: "Wer kommt?" },
    ];
    const html = renderToStaticMarkup(<MessageToasts />);
    expect(html).toContain("Hallo");
    expect(html).not.toContain("Wer kommt?");
  });

  it("shows who rings into a voice channel, above the rest (GEL-202)", () => {
    shown.toasts = [{ ...base, preview: "Hallo" }];
    shown.rings = [
      {
        id: "r1",
        at: "2026-12-20T10:00:00Z",
        from: { id: "ada", name: "Ada", avatar_url: null },
        serverId: "srv",
        serverName: "Runde",
        channelId: "lounge",
        channelName: "Lounge",
      },
    ];
    const html = renderToStaticMarkup(<MessageToasts />);
    expect(html.indexOf("Ada ruft dich in Lounge")).toBeGreaterThan(-1);
    expect(html.indexOf("Ada ruft dich in Lounge")).toBeLessThan(
      html.indexOf("Hallo"),
    );
    expect(html).toMatch(/<button[^>]*>Beitreten<\/button>/);
    expect(html).toMatch(/<button[^>]*>Nicht jetzt<\/button>/);
  });
});
