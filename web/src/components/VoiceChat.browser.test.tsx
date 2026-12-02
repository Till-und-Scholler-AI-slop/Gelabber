import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "./chat.css";
import "../voice/room.css";
import type { Badge } from "../messages/notifyLevel.ts";

const fixture = vi.hoisted(() => ({
  badges: {} as Record<string, Badge>,
}));
vi.mock("../messages/useBadge.ts", () => ({
  useBadge: ({ channelId }: { channelId?: string }) =>
    fixture.badges[channelId ?? ""] ?? { count: 0, dot: false },
}));

import {
  MEMBERS_DEFAULT,
  RAIL_WIDTH,
  SIDEBAR_DEFAULT,
  memberListShown,
} from "./sidebarLayout.ts";
import { VoiceChatFrame, VoiceChatTitle } from "./VoiceChat.tsx";
import {
  CHAT_DEFAULT,
  CHAT_MIN,
  STAGE_MIN,
  askForVoiceChat,
  setVoiceChatKino,
  showChatPreview,
  useVoiceChatState,
} from "./voiceChatState.ts";

/** The workspace around a voice channel's page: the rail and the channel
 * list, and the member list where it stands beside the page. */
function Workspace({
  members = true,
  narrow = false,
}: {
  members?: boolean;
  /** A window whose channel list and member list are drawers. */
  narrow?: boolean;
}) {
  useEffect(() => (members ? memberListShown() : undefined), [members]);
  return (
    <QueryClientProvider client={new QueryClient()}>
      <div style={{ display: "flex", width: "100vw", height: "100vh" }}>
        {narrow ? null : (
          <nav style={{ flex: "none", width: RAIL_WIDTH + SIDEBAR_DEFAULT }} />
        )}
        <main
          style={{ display: "flex", flex: 1, minWidth: 0, overflow: "hidden" }}
        >
          <VoiceChatFrame
            channelId="lobby"
            channelName="Lobby"
            stage={(toggle) => (
              <>
                <header className="lr-channel-header">
                  <h1>Lobby</h1>
                  <span className="lr-channel-header-spacer" />
                  {toggle}
                </header>
                {/* The room before the call: its free seats (VoiceRoom.tsx). */}
                <section className="voice-room" data-testid="stage">
                  <ul className="voice-room-participants">
                    <li className="voice-room-seat">Platz frei</li>
                    <li className="voice-room-seat">Platz frei</li>
                    <li className="voice-room-seat">Platz frei</li>
                  </ul>
                </section>
              </>
            )}
            chat={(close) => (
              <>
                <header className="lr-channel-header">
                  <VoiceChatTitle />
                  <span className="lr-channel-header-spacer" />
                  {close}
                </header>
                <p>Nachrichten</p>
              </>
            )}
          />
          {members && !narrow ? (
            <aside style={{ flex: "none", width: MEMBERS_DEFAULT }} />
          ) : null}
        </main>
      </div>
    </QueryClientProvider>
  );
}

const toggle = () => page.getByRole("button", { name: "Chat", exact: true });
const chat = () => page.getByRole("complementary", { name: "Chat von Lobby" });
const widthOf = (element: Element) => element.getBoundingClientRect().width;

beforeEach(async () => {
  await page.viewport(1280, 800);
  localStorage.clear();
  fixture.badges = {};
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
afterEach(() => localStorage.clear());

describe("the chat of a voice channel (GEL-211)", () => {
  it("opens beside a stage that keeps its minimum at 1280", async () => {
    const screen = await render(<Workspace />);
    await expect.element(chat()).not.toBeInTheDocument();
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
    const stage = screen.container.querySelector(".voice-channel-stage")!;
    expect(widthOf(stage)).toBeGreaterThanOrEqual(STAGE_MIN);
    expect(widthOf(chat().element())).toBeGreaterThanOrEqual(CHAT_MIN);
    // Side by side: the chat starts where the stage ends.
    expect(
      chat().element().getBoundingClientRect().left,
    ).toBeGreaterThanOrEqual(stage.getBoundingClientRect().right);
    // The stage's minimum holds two of the room's cards in a row, so three
    // free seats take two rows and the way into the call stays on screen.
    const [first, second, third] = [
      ...stage.querySelectorAll(".voice-room-seat"),
    ].map((seat) => seat.getBoundingClientRect());
    expect(second.top).toBe(first.top);
    expect(third.top).toBeGreaterThan(first.top);
  });

  it("takes its chosen width where the page has room", async () => {
    await render(<Workspace members={false} />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(widthOf(chat().element())).toBe(CHAT_DEFAULT);
  });

  it("remembers the open column and its width in this browser", async () => {
    await render(<Workspace members={false} />);
    await userEvent.click(toggle());
    expect(localStorage.getItem("gelabber.voiceChat.open")).toBe("1");
    const edge = page.getByRole("separator", { name: "Breite des Chats" });
    edge.element().focus();
    await userEvent.keyboard("{ArrowLeft}");
    await expect
      .element(edge)
      .toHaveAttribute("aria-valuenow", String(CHAT_DEFAULT + 16));
    expect(widthOf(chat().element())).toBe(CHAT_DEFAULT + 16);
    expect(localStorage.getItem("gelabber.voiceChat.width")).toBe(
      String(CHAT_DEFAULT + 16),
    );
    await userEvent.click(toggle());
    await expect.element(chat()).not.toBeInTheDocument();
    expect(localStorage.getItem("gelabber.voiceChat.open")).toBeNull();
  });

  it("closes from its edge and hands the focus to the button", async () => {
    await render(<Workspace />);
    await userEvent.click(toggle());
    page.getByRole("separator", { name: "Breite des Chats" }).element().focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
  });

  it("says what is unread on the button while the chat is closed", async () => {
    fixture.badges = { lobby: { count: 2, dot: true } };
    await render(<Workspace />);
    await expect
      .element(toggle())
      .toHaveAccessibleDescription("2 ungelesene Benachrichtigungen");
    await expect
      .element(
        page.getByRole("img", { name: "2 ungelesene Benachrichtigungen" }),
      )
      .toHaveTextContent("2");
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    // Only the tooltip is left to describe it.
    await expect
      .element(toggle())
      .toHaveAccessibleDescription("Chat ausblenden");
    await expect
      .element(
        page.getByRole("img", { name: "2 ungelesene Benachrichtigungen" }),
      )
      .not.toBeInTheDocument();
  });

  it("shows a dot for unread messages without a mention", async () => {
    fixture.badges = { lobby: { count: 0, dot: true } };
    await render(<Workspace />);
    await expect
      .element(page.getByRole("img", { name: "Ungelesene Nachrichten" }))
      .toBeVisible();
  });

  it("takes the stage's place in a narrow window, and gives it back", async () => {
    await page.viewport(600, 800);
    const screen = await render(<Workspace narrow />);
    const stage = screen.container.querySelector<HTMLElement>(
      ".voice-channel-stage",
    )!;
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(stage.offsetParent).toBeNull();
    expect(widthOf(chat().element())).toBe(600);
    const close = page.getByRole("button", { name: "Chat schließen" });
    await expect.element(close).toHaveFocus();
    // A phone opens a voice channel on its stage the next time.
    expect(localStorage.getItem("gelabber.voiceChat.open")).toBeNull();
    await userEvent.click(close);
    await expect.element(chat()).not.toBeInTheDocument();
    expect(stage.offsetParent).not.toBeNull();
    await expect.element(toggle()).toHaveFocus();
  });

  it("shows a new message over the stage and opens the chat from it", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showChatPreview({
      channelId: "lobby",
      author: "Ada",
      authorAvatar: null,
      text: "Wer kommt mit?",
      mentioned: false,
    });
    const preview = page.getByRole("button", {
      name: "Chat öffnen: Ada: Wer kommt mit?",
    });
    await expect.element(preview).toBeVisible();
    await userEvent.click(preview);
    await expect.element(chat()).toBeVisible();
    await expect.element(preview).not.toBeInTheDocument();
  });

  it("shows no preview of another channel's chat", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showChatPreview({
      channelId: "other",
      author: "Ada",
      authorAvatar: null,
      text: "Wer kommt mit?",
      mentioned: false,
    });
    await expect.element(toggle()).toBeVisible();
    expect(document.querySelector(".voice-chat-preview")).toBeNull();
  });

  it("opens when a toast or a notification asked for it", async () => {
    askForVoiceChat("lobby");
    await render(<Workspace />);
    await expect.element(chat()).toBeVisible();
  });

  it("makes way in Kino", async () => {
    await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    setVoiceChatKino(true);
    await expect.element(chat()).not.toBeInTheDocument();
    setVoiceChatKino(false);
    await expect.element(chat()).toBeVisible();
  });
});
