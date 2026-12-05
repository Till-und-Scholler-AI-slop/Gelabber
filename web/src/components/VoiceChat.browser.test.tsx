import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";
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

import { TOAST_HOLD_MS } from "../messages/notify.ts";
import { clearMessageToasts, useMessageToasts } from "../messages/toasts.ts";
import { MemberPanelToggle } from "./MemberPanel.tsx";
import {
  setMemberPanelChatRoom,
  setMemberPanelHidden,
  useMemberPanelHidden,
} from "./memberPanelState.ts";
import {
  RAIL_WIDTH,
  memberListShown,
  setSidebarWidth,
} from "./sidebarLayout.ts";
import { useFittedWidths } from "./sidebarWidths.ts";
import { VoiceChatFrame } from "./VoiceChat.tsx";
import { useMediaSettings } from "../voice/settings.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import {
  CHAT_DEFAULT,
  CHAT_MIN,
  STAGE_MIN,
  STAGE_MIN_BUSY,
  askForVoiceChat,
  setVoiceChatKino,
  useVoiceChatKinoLeave,
  useVoiceChatState,
} from "./voiceChatState.ts";

/** A stage in Kino that leaves it when the chat asks, as VoiceRoom.tsx. */
function KinoStage() {
  const [kino, setKino] = useState(true);
  useEffect(() => {
    if (!kino) return;
    setVoiceChatKino(true);
    return () => setVoiceChatKino(false);
  }, [kino]);
  useVoiceChatKinoLeave(() => setKino(false));
  return kino ? <p>Kino</p> : null;
}

/** The workspace around a voice channel's page: the rail and the channel
 * list, and the member list where it stands beside the page. */
function Workspace({
  members = true,
  narrow = false,
  kino = false,
  compact = false,
  drawer = false,
  toasts = false,
}: {
  /** The window's message toasts (MessageToasts.tsx), one card high. */
  toasts?: boolean;
  members?: boolean;
  /** The member list is a drawer behind a button fixed at the window's
   * right edge, as at 1130 px or less (MemberPanel.tsx). */
  drawer?: boolean;
  /** As VoiceRoom.tsx: a stage header of 640 or less. */
  compact?: boolean;
  /** The stage starts in Kino. */
  kino?: boolean;
  /** A window whose channel list and member list are drawers. */
  narrow?: boolean;
}) {
  // As MemberPanel.tsx: beside the page while it is not hidden.
  const hidden = useMemberPanelHidden();
  const fitted = useFittedWidths();
  const beside = members && !narrow && !hidden;
  useEffect(() => (beside ? memberListShown() : undefined), [beside]);
  return (
    <QueryClientProvider client={new QueryClient()}>
      <div style={{ display: "flex", width: "100vw", height: "100vh" }}>
        {narrow ? null : (
          <nav style={{ flex: "none", width: RAIL_WIDTH + fitted.sidebar }} />
        )}
        <main
          // The workspace's own class, whose rules make room for the
          // drawer's button; its column direction is the page's own.
          className="workspace-main"
          style={{
            display: "flex",
            flex: 1,
            flexDirection: "row",
            minWidth: 0,
            overflow: "hidden",
          }}
        >
          {narrow ? (
            // As WorkspaceLayout.tsx: the channel drawer's button, laid
            // over the start of the page's header on a phone.
            <header className="workspace-mobile-topbar">
              <button type="button" className="workspace-navigation-trigger">
                Kanäle
              </button>
            </header>
          ) : null}
          <VoiceChatFrame
            channelId="lobby"
            channelName="Lobby"
            stage={(toggle) => (
              <>
                <header
                  className={`lr-channel-header${compact ? " is-compact" : ""}`}
                >
                  <h1>Lobby</h1>
                  <span className="lr-channel-header-spacer" />
                  {toggle}
                  <MemberPanelToggle />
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
            chat={(actions, title) => (
              <>
                <header className="lr-channel-header">
                  {title}
                  {/* As MessagePane.tsx: the search, the bell. */}
                  <label className="lr-header-search ui-field-shell">
                    <input aria-label="Nachrichten durchsuchen" />
                  </label>
                  {/* As NotificationSettingsDialog.tsx NotificationBell. */}
                  <button type="button" className="lr-header-icon notify-bell">
                    Glocke
                  </button>
                  {actions}
                </header>
                <p>Nachrichten</p>
                {/* As Composer.tsx. */}
                <form className="lr-composer">
                  <textarea aria-label="Nachricht an Lobby" />
                </form>
              </>
            )}
          />
          {kino ? <KinoStage /> : null}
          {drawer ? (
            // As MemberPanel.tsx: an icon, the word and the count.
            <button type="button" className="member-drawer-trigger">
              <svg width="18" height="18" aria-hidden="true" />
              <span className="member-drawer-trigger-label">Mitglieder</span>
              <span className="member-drawer-trigger-count">5</span>
            </button>
          ) : null}
          {beside ? (
            <aside
              aria-label="Mitglieder"
              style={{ flex: "none", width: fitted.members }}
            />
          ) : null}
        </main>
      </div>
      {toasts ? (
        <div className="gel-message-toasts">
          <div className="ui-message-toast" style={{ height: 120 }} />
        </div>
      ) : null}
    </QueryClientProvider>
  );
}

const toggle = () => page.getByRole("button", { name: "Chat", exact: true });
const chat = () => page.getByRole("complementary", { name: "Chat in Lobby" });
const widthOf = (element: Element) => element.getBoundingClientRect().width;
const memberList = () =>
  page.getByRole("complementary", { name: "Mitglieder" });
const memberToggle = () =>
  page.getByRole("button", { name: "Mitgliederliste", exact: true });
/** A new message of the closed chat of `channelId`, over its stage. */
const showPreview = (text: string, channelId = "lobby") =>
  useMessageToasts.getState().push({
    stage: true,
    voiceChat: true,
    channelId,
    serverId: "s1",
    dm: false,
    channelLabel: "Lobby",
    author: "Ada",
    authorAvatar: null,
    mentioned: false,
    preview: text,
  });

/** The chat's heading as a screen reader reads it. */
const heading = () =>
  [...chat().element().querySelectorAll("h2 > span")]
    .map((part) => part.textContent)
    .join(" ");
const stageOf = (container: HTMLElement) =>
  container.querySelector<HTMLElement>(".voice-channel-stage")!;

beforeEach(async () => {
  await page.viewport(1280, 800);
  localStorage.clear();
  fixture.badges = {};
  setSidebarWidth("channels", null);
  setSidebarWidth("members", null);
  setMemberPanelHidden(false);
  setMemberPanelChatRoom(false);
  clearMessageToasts();
  useMediaSettings.getState().patch({ voiceChatPreview: true });
  useVoiceRoster.setState({ byServer: {}, live: {}, watches: {} });
  useVoice.setState({ ...IDLE_VOICE });
  useVoiceChatState.setState({
    open: false,
    width: null,
    panel: null,
    kino: false,
    page: null,
    asked: null,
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
    // It could grow by a few pixels only: no edge to drag (GEL-512).
    expect(
      page.getByRole("separator", { name: "Breite des Chats" }).query(),
    ).toBeNull();
    // Side by side: the chat starts where the stage ends.
    expect(
      chat().element().getBoundingClientRect().left,
    ).toBeGreaterThanOrEqual(stage.getBoundingClientRect().right);
    // The stage's minimum holds two of the room's cards in a row, so three
    // free seats take two rows.
    const [first, second, third] = [
      ...stage.querySelectorAll(".voice-room-seat"),
    ].map((seat) => seat.getBoundingClientRect());
    expect(second.top).toBe(first.top);
    expect(third.top).toBeGreaterThan(first.top);
  });

  // Design review F18 (GEL-512): where the members button reads
  // "Mitglieder 5", the Chat button says its word too.
  it("says Chat beside its icon where the members button shows its label", async () => {
    await page.viewport(1000, 800);
    const screen = await render(<Workspace />);
    const label = () =>
      screen.container.querySelector(".voice-chat-toggle-label")!;
    expect(label().textContent).toBe("Chat");
    expect(getComputedStyle(label()).display).not.toBe("none");
    await page.viewport(1280, 800);
    await expect.poll(() => getComputedStyle(label()).display).toBe("none");
    await page.viewport(800, 800);
    await expect.poll(() => getComputedStyle(label()).display).toBe("none");
  });

  // Design review F20 (GEL-512): beside the members drawer's button the
  // narrow column keeps its word "Chat"; the search folds away first, and
  // still opens over the title from the keys.
  // Design review F20 (GEL-512): beside the members drawer's button a
  // narrow column keeps its title, its search button and its bell; the
  // members button drops its word.
  it("keeps its title and search beside the members drawer", async () => {
    await page.viewport(1060, 800);
    const screen = await render(<Workspace members={false} drawer />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    const column = chat().element();
    expect(widthOf(column)).toBeLessThan(320);
    const word = column.querySelector(".voice-chat-title > span")!;
    expect(getComputedStyle(word).display).not.toBe("none");
    expect(widthOf(word)).toBeGreaterThan(0);
    const search = column.querySelector<HTMLElement>(".lr-header-search")!;
    expect(widthOf(search)).toBe(34);
    const trigger = screen.container.querySelector(".member-drawer-trigger")!;
    const label = trigger.querySelector(".member-drawer-trigger-label")!;
    expect(getComputedStyle(label).display).toBe("none");
    // In this order, and nothing runs under the drawer's button.
    const bell = column.querySelector(".lr-header-icon")!;
    const right = (element: Element) => element.getBoundingClientRect().right;
    const left = (element: Element) => element.getBoundingClientRect().left;
    expect(right(word)).toBeLessThanOrEqual(left(search));
    expect(right(search)).toBeLessThanOrEqual(left(bell));
    expect(right(bell)).toBeLessThanOrEqual(left(trigger));
  });

  it("keeps the members button's word where the column has room", async () => {
    await page.viewport(1130, 800);
    const screen = await render(<Workspace members={false} drawer />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    const column = chat().element();
    expect(widthOf(column)).toBeGreaterThanOrEqual(320);
    const search = column.querySelector(".lr-header-search")!;
    expect(widthOf(search)).toBe(34);
    const word = column.querySelector(".voice-chat-title > span")!;
    expect(getComputedStyle(word).display).not.toBe("none");
    const trigger = screen.container.querySelector(".member-drawer-trigger")!;
    const label = trigger.querySelector(".member-drawer-trigger-label")!;
    expect(getComputedStyle(label).display).not.toBe("none");
    const bell = column.querySelector(".lr-header-icon")!;
    expect(bell.getBoundingClientRect().right).toBeLessThanOrEqual(
      trigger.getBoundingClientRect().left,
    );
  });

  it("stays an icon in a compact stage header", async () => {
    await page.viewport(1000, 800);
    const screen = await render(<Workspace compact />);
    const label = screen.container.querySelector(".voice-chat-toggle-label")!;
    expect(getComputedStyle(label).display).toBe("none");
  });

  it("is titled Chat beside the stage", async () => {
    await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(heading()).toBe("Chat");
    // Design review F10 (GEL-512): the voice chat's own glyph, the bubble
    // with lines, apart from the home button's and the overview's plain
    // bubble.
    const lines = (element: Element) =>
      [...element.querySelectorAll("svg path")].some(
        (path) => path.getAttribute("d") === "M8 9h8M8 13h5",
      );
    expect(lines(toggle().element())).toBe(true);
    expect(lines(chat().element().querySelector("h2")!)).toBe(true);
  });

  // Design review F24 (GEL-512): seven people in the room, and the stage
  // beside the chat keeps three of their cards in a row; the member list
  // makes way for it.
  it("keeps a busy stage three cards wide beside the chat", async () => {
    useVoiceRoster.setState({
      byServer: {
        s1: Object.fromEntries(
          [1, 2, 3, 4, 5, 6, 7].map((n) => [
            `u${n}`,
            { channelId: "lobby", muted: false, deafened: false },
          ]),
        ),
      },
    });
    const screen = await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await expect.element(memberList()).not.toBeInTheDocument();
    const stage = stageOf(screen.container);
    expect(widthOf(stage)).toBeGreaterThanOrEqual(STAGE_MIN_BUSY);
    expect(widthOf(chat().element())).toBeGreaterThanOrEqual(CHAT_MIN);
    // The room's three cards (room.css) share one row.
    const tops = [...screen.container.querySelectorAll(".voice-room-seat")].map(
      (seat) => seat.getBoundingClientRect().top,
    );
    expect(tops).toHaveLength(3);
    expect(new Set(tops).size).toBe(1);
  });

  it("covers a stage with a Live where three cards do not fit beside it", async () => {
    await page.viewport(1200, 800);
    useVoiceRoster.setState({
      byServer: {
        s1: { u1: { channelId: "lobby", muted: false, deafened: false } },
      },
      live: { s1: { lobby: { u1: { s: true } } } },
    });
    useVoice.setState({ status: "joined", serverId: "s1", channelId: "lobby" });
    await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(chat().element().classList.contains("is-panel")).toBe(true);
  });

  // Outside the call a Live shows no picture (VoiceRoom.tsx), only cards.
  it("keeps the narrow stage for a Live outside the call", async () => {
    await page.viewport(1200, 800);
    useVoiceRoster.setState({
      byServer: {
        s1: { u1: { channelId: "lobby", muted: false, deafened: false } },
      },
      live: { s1: { lobby: { u1: { s: true } } } },
    });
    await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(chat().element().classList.contains("is-column")).toBe(true);
  });

  // Design review F1: the call comes first, so the member list makes way
  // before the stage does.
  it("folds the member list where only its room lets the chat beside the stage", async () => {
    await page.viewport(1200, 800);
    const screen = await render(<Workspace />);
    await expect.element(memberList()).toBeInTheDocument();
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await expect.element(memberList()).not.toBeInTheDocument();
    const stage = stageOf(screen.container);
    expect(stage.offsetParent).not.toBeNull();
    expect(widthOf(stage)).toBeGreaterThanOrEqual(STAGE_MIN);
    expect(widthOf(chat().element())).toBe(CHAT_DEFAULT);
    // Folded for the chat only: the list's own setting stays.
    expect(localStorage.getItem("gelabber.members.hidden")).toBeNull();
    await userEvent.click(toggle());
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(memberList()).toBeInTheDocument();
  });

  it("shows the member list again from its button, and the chat's button folds it", async () => {
    await page.viewport(1200, 800);
    await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(memberList()).not.toBeInTheDocument();
    await expect
      .element(memberToggle())
      .toHaveAttribute("aria-pressed", "false");
    await userEvent.click(memberToggle());
    await expect.element(memberList()).toBeInTheDocument();
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await expect.element(memberList()).not.toBeInTheDocument();
    expect(localStorage.getItem("gelabber.members.hidden")).toBeNull();
  });

  // Design review F2 and F7: where the chat takes the stage's place even
  // without the member list, it names the channel and keeps the list's
  // button.
  it("names the channel and keeps the member list's button in the stage's place", async () => {
    await page.viewport(1150, 800);
    setSidebarWidth("channels", 360);
    const screen = await render(<Workspace />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    expect(stageOf(screen.container).offsetParent).toBeNull();
    expect(heading()).toBe("Lobby Chat");
    await expect.element(memberList()).toBeInTheDocument();
    await userEvent.click(
      chat().getByRole("button", { name: "Mitgliederliste" }),
    );
    await expect.element(memberList()).not.toBeInTheDocument();
    await expect.element(chat()).toBeVisible();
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
    await render(<Workspace members={false} />);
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
      .toHaveAccessibleDescription("Chat schließen (C)");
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

  // Design review F19 (GEL-512): on a phone the chat over the stage closes
  // from its header's start, not between two other buttons, and its bell
  // waits in the voice row's menu.
  it("closes from the start of its header on a phone", async () => {
    await page.viewport(390, 800);
    await render(<Workspace narrow />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    const header = chat().element().querySelector(".lr-channel-header")!;
    const close = page.getByRole("button", { name: "Chat schließen" });
    await expect.element(close).toHaveFocus();
    const title = header.querySelector("h2")!.getBoundingClientRect();
    const back = close.element().getBoundingClientRect();
    expect(back.right).toBeLessThanOrEqual(title.left);
    // Clear of the channel drawer's button over the header's start.
    const drawer = page
      .getByRole("button", { name: "Kanäle" })
      .element()
      .getBoundingClientRect();
    expect(back.left).toBeGreaterThanOrEqual(drawer.right + 4);
    // Its arrow in its middle.
    const arrow = close.element().querySelector("svg")!.getBoundingClientRect();
    expect(arrow.left + arrow.width / 2).toBeCloseTo(
      back.left + back.width / 2,
      0,
    );
    // Nothing else in the header is a button between it and the title.
    const buttons = [...header.querySelectorAll("button")].filter(
      (button) => button.getClientRects().length > 0,
    );
    expect(buttons[0]).toBe(close.element());
    expect(
      [...header.querySelectorAll(".lr-header-icon")].filter(
        (button) =>
          button.getClientRects().length > 0 && button.textContent === "Glocke",
      ),
    ).toHaveLength(0);
    await userEvent.click(close);
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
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
    showPreview("Wer kommt mit?");
    const preview = page.getByRole("button", {
      name: "Chat öffnen: Ada: Wer kommt mit?",
    });
    await expect.element(preview).toBeVisible();
    await userEvent.click(preview);
    await expect.element(chat()).toBeVisible();
    await expect.element(preview).not.toBeInTheDocument();
  });

  // Design review F17 (GEL-512): under the Chat button, in the stage's top
  // right corner, and under the window's message toasts where they show.
  it("shows the preview under the Chat button, clear of the toasts", async () => {
    const screen = await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Wer kommt mit?");
    const card = () =>
      screen.container.querySelector(".voice-chat-preview .ui-message-toast")!;
    await expect.poll(() => card()).toBeTruthy();
    const stage = stageOf(screen.container).getBoundingClientRect();
    const header = screen.container
      .querySelector(".lr-channel-header")!
      .getBoundingClientRect();
    // The card slides in: where it lands is its box's.
    const box = () =>
      screen.container
        .querySelector(".voice-chat-preview")!
        .getBoundingClientRect();
    const at = box();
    expect(at.right).toBe(stage.right - 12);
    expect(at.top).toBe(header.bottom + 12);
    expect(at.right).toBeGreaterThan(
      toggle().element().getBoundingClientRect().right,
    );

    await screen.unmount();
    clearMessageToasts();

    // The window's toasts reach over that corner: the card starts under
    // them.
    const again = await render(<Workspace toasts />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Und wann?");
    const toasts = document
      .querySelector(".gel-message-toasts")!
      .getBoundingClientRect();
    await expect
      .poll(
        () =>
          again.container
            .querySelector(".voice-chat-preview")!
            .getBoundingClientRect().top,
      )
      .toBe(toasts.bottom + 12);
  });

  it("moves the preview under the toasts when the stage widens under them", async () => {
    // A member list 360 wide keeps the card's corner left of the toasts.
    setSidebarWidth("members", 360);
    const screen = await render(<Workspace toasts />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Wer kommt mit?");
    const box = () =>
      screen.container
        .querySelector(".voice-chat-preview")!
        .getBoundingClientRect();
    const toasts = document
      .querySelector(".gel-message-toasts")!
      .getBoundingClientRect();
    await expect
      .poll(() => screen.container.querySelector(".voice-chat-preview > *"))
      .toBeTruthy();
    expect(box().right).toBeLessThanOrEqual(toasts.left);
    const header = screen.container
      .querySelector(".lr-channel-header")!
      .getBoundingClientRect();
    expect(box().top).toBe(header.bottom + 12);
    // The observers' first round is over: two frames.
    for (let frame = 0; frame < 2; frame += 1)
      await new Promise((done) => requestAnimationFrame(done));
    // A narrower list lets the stage reach under the toasts: the card too.
    setSidebarWidth("members", 300);
    await expect.poll(() => box().top).toBe(toasts.bottom + 12);
  });

  it("turns the preview off from its card", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Wer kommt mit?");
    const off = page.getByRole("button", { name: "Vorschau ausschalten" });
    await userEvent.click(off);
    await expect.element(off).not.toBeInTheDocument();
    expect(useMediaSettings.getState().voiceChatPreview).toBe(false);
  });

  // Design review F3: the preview holds, counts and leaves as a toast does.
  it("holds the preview while the pointer is on it", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    try {
      await render(<Workspace />);
      await expect.element(toggle()).toBeVisible();
      showPreview("Wer kommt mit?");
      const preview = page.getByRole("button", {
        name: "Chat öffnen: Ada: Wer kommt mit?",
      });
      await expect.element(preview).toBeVisible();
      await userEvent.hover(preview);
      vi.advanceTimersByTime(TOAST_HOLD_MS * 2);
      // Still there, not on its way out: a card leaving stays visible
      // through its exit.
      expect(useMessageToasts.getState().toasts).toHaveLength(1);
      await expect.element(preview).toBeVisible();
      await userEvent.unhover(preview);
      vi.advanceTimersByTime(TOAST_HOLD_MS);
      await expect.element(preview).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("counts the messages of a burst on the preview", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Wer kommt mit?");
    showPreview("Und wann?");
    showPreview("Ich bin dabei");
    await expect
      .element(
        page.getByRole("button", {
          name: "Chat öffnen: Ada · 3 neu: Ich bin dabei",
        }),
      )
      .toBeVisible();
    expect(
      document.querySelector(".voice-chat-preview .ui-message-toast__who")
        ?.textContent,
    ).toBe("Ada · 3 neu");
    // One card, not three, and none with the other toasts.
    expect(
      document.querySelectorAll(".voice-chat-preview .ui-message-toast"),
    ).toHaveLength(1);
  });

  it("shows no preview of another channel's chat", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    showPreview("Wer kommt mit?", "other");
    await expect.element(toggle()).toBeVisible();
    expect(
      document.querySelector(".voice-chat-preview .ui-message-toast"),
    ).toBeNull();
  });

  // Design review F14: a live region that comes with its content is often
  // not announced; this one is on the page before the first card.
  it("has the preview's live region before any message", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toBeVisible();
    const region = document.querySelector(".voice-chat-preview");
    expect(region?.getAttribute("aria-live")).toBe("polite");
    expect(region?.children).toHaveLength(0);
    showPreview("Wer kommt mit?");
    await expect
      .element(
        page.getByRole("button", { name: "Chat öffnen: Ada: Wer kommt mit?" }),
      )
      .toBeVisible();
    expect(document.querySelector(".voice-chat-preview")).toBe(region);
  });

  it("opens when a toast or a notification asked for it", async () => {
    askForVoiceChat("lobby");
    await render(<Workspace />);
    await expect.element(chat()).toBeVisible();
  });

  // Design review F4: in Kino the preview's click opens the chat too.
  it("leaves Kino from the preview, onto the open chat", async () => {
    await render(<Workspace kino />);
    await expect.element(page.getByText("Kino")).toBeVisible();
    showPreview("Wer kommt mit?");
    await userEvent.click(
      page.getByRole("button", { name: "Chat öffnen: Ada: Wer kommt mit?" }),
    );
    await expect.element(page.getByText("Kino")).not.toBeInTheDocument();
    await expect.element(chat()).toBeVisible();
  });

  // Design review F8: a key to the chat and Esc back out of it.
  it("shows and hides with C, but not while typing", async () => {
    await render(<Workspace />);
    await expect.element(toggle()).toHaveAttribute("aria-keyshortcuts", "C");
    await userEvent.keyboard("c");
    await expect.element(chat()).toBeVisible();
    const composer = page.getByRole("textbox", { name: "Nachricht an Lobby" });
    await userEvent.type(composer, "ciao");
    await expect.element(composer).toHaveValue("ciao");
    await expect.element(chat()).toBeVisible();
    (document.activeElement as HTMLElement).blur();
    await userEvent.keyboard("c");
    await expect.element(chat()).not.toBeInTheDocument();
  });

  it("leaves Kino with C, onto the open chat", async () => {
    await render(<Workspace kino />);
    await expect.element(page.getByText("Kino")).toBeVisible();
    await userEvent.keyboard("c");
    await expect.element(page.getByText("Kino")).not.toBeInTheDocument();
    await expect.element(chat()).toBeVisible();
  });

  it("hands Esc from the empty composer to the chat's button", async () => {
    await render(<Workspace />);
    await userEvent.click(toggle());
    const composer = page.getByRole("textbox", { name: "Nachricht an Lobby" });
    await userEvent.type(composer, "Hallo");
    await userEvent.keyboard("{Escape}");
    await expect.element(composer).toHaveFocus();
    await userEvent.clear(composer);
    await userEvent.keyboard("{Escape}");
    await expect.element(toggle()).toHaveFocus();
    // Beside the stage the chat stays open.
    await expect.element(chat()).toBeVisible();
  });

  it("closes from the empty composer with Esc where it covers the stage", async () => {
    await page.viewport(700, 800);
    await render(<Workspace narrow />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await userEvent.click(
      page.getByRole("textbox", { name: "Nachricht an Lobby" }),
    );
    await userEvent.keyboard("{Escape}");
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
  });

  // Design review F15: a phone's back button closes the covering chat.
  it("closes with the back button where it covers the stage", async () => {
    await page.viewport(600, 800);
    await render(<Workspace narrow />);
    await userEvent.click(toggle());
    await expect.element(chat()).toBeVisible();
    await expect.poll(() => window.history.state?.voiceChat).toBe(true);
    window.history.back();
    await expect.element(chat()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
    expect(window.history.state?.voiceChat).toBeUndefined();
  });

  it("takes its step back with it when closed by its button", async () => {
    await page.viewport(600, 800);
    await render(<Workspace narrow />);
    await userEvent.click(toggle());
    await expect.poll(() => window.history.state?.voiceChat).toBe(true);
    await userEvent.click(page.getByRole("button", { name: "Chat schließen" }));
    await expect.element(chat()).not.toBeInTheDocument();
    // The next back leaves the page, not a closed chat.
    await expect.poll(() => window.history.state?.voiceChat).toBeUndefined();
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
