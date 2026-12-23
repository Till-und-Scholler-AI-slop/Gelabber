import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import { TOAST_HOLD_MS } from "../messages/notify.ts";
import { clearMessageToasts, useMessageToasts } from "../messages/toasts.ts";
import {
  MEMBERS_DEFAULT,
  SIDEBAR_DEFAULT,
  fitWidths,
} from "./sidebarLayout.ts";
import { pageWidth } from "./sidebarWidths.ts";
import {
  CHAT_DEFAULT,
  CHAT_MAX,
  CHAT_MIN,
  STAGE_MIN,
  STAGE_MIN_BUSY,
  askForVoiceChat,
  chatDragWidth,
  chatEdgeKey,
  chatEdgeMoves,
  chatKey,
  chatShown,
  composerEscape,
  messagePopup,
  setVoiceChatKino,
  setVoiceChatPage,
  setVoiceChatShown,
  setVoiceChatWidth,
  takeVoiceChatAsk,
  useVoiceChatState,
  stageMin,
  viewedConversation,
  voiceChatLayout,
} from "./voiceChatState.ts";

const items = new Map<string, string>();
beforeAll(() => {
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => items.set(key, value),
    removeItem: (key: string) => items.delete(key),
  });
});
beforeEach(() => {
  items.clear();
  useVoiceChatState.setState({
    open: false,
    width: null,
    panel: null,
    kino: false,
    page: null,
    asked: null,
  });
});

/** The page of a window this wide, with both sidebars at their defaults. */
function pageOf(viewport: number, membersShown = true): number {
  const fitted = fitWidths({
    viewport,
    sidebar: SIDEBAR_DEFAULT,
    members: MEMBERS_DEFAULT,
    collapsed: false,
    membersShown,
  });
  return pageWidth({ viewport, fitted, collapsed: false, membersShown });
}

describe("stage and chat side by side", () => {
  it("fits both into a window 1280 wide with both sidebars open", () => {
    const page = pageOf(1280);
    const layout = voiceChatLayout(page, CHAT_DEFAULT);
    expect(layout.mode).toBe("column");
    if (layout.mode !== "column") return;
    expect(page - layout.chat).toBeGreaterThanOrEqual(STAGE_MIN);
    expect(layout.chat).toBeGreaterThanOrEqual(CHAT_MIN);
  });

  it("gives the chat its chosen width where the stage keeps its minimum", () => {
    expect(voiceChatLayout(1200, 400)).toEqual({
      mode: "column",
      chat: 400,
      max: CHAT_MAX,
    });
  });

  it("takes from the chosen width before the stage goes under its minimum", () => {
    const page = STAGE_MIN + CHAT_MIN + 40;
    expect(voiceChatLayout(page, 500)).toEqual({
      mode: "column",
      chat: CHAT_MIN + 40,
      max: CHAT_MIN + 40,
    });
  });

  it("puts the chat in the stage's place where both do not fit", () => {
    expect(voiceChatLayout(STAGE_MIN + CHAT_MIN, CHAT_DEFAULT).mode).toBe(
      "column",
    );
    expect(voiceChatLayout(STAGE_MIN + CHAT_MIN - 1, CHAT_DEFAULT)).toEqual({
      mode: "panel",
    });
    expect(voiceChatLayout(pageOf(390), CHAT_DEFAULT)).toEqual({
      mode: "panel",
    });
  });
});

// Design review F24 (GEL-512): beside the chat a busy room keeps three
// cards in a row, not two.
describe("the stage's minimum beside the chat", () => {
  it("is two cards for a few people and three for more or a Live", () => {
    expect(stageMin(0, false)).toBe(STAGE_MIN);
    expect(stageMin(6, false)).toBe(STAGE_MIN);
    expect(stageMin(7, false)).toBe(STAGE_MIN_BUSY);
    expect(stageMin(2, true)).toBe(STAGE_MIN_BUSY);
    expect(STAGE_MIN_BUSY).toBe(3 * 200 + 2 * 12 + 2 * 28);
  });

  it("puts the chat in a busy stage's place where it keeps no three cards", () => {
    const page = pageOf(1280);
    expect(voiceChatLayout(page, CHAT_DEFAULT).mode).toBe("column");
    expect(voiceChatLayout(page, CHAT_DEFAULT, STAGE_MIN_BUSY)).toEqual({
      mode: "panel",
    });
    expect(
      voiceChatLayout(STAGE_MIN_BUSY + CHAT_MIN, CHAT_DEFAULT, STAGE_MIN_BUSY),
    ).toEqual({ mode: "column", chat: CHAT_MIN, max: CHAT_MIN });
  });
});

describe("whether the chat shows", () => {
  it("remembers the column for every voice channel, per browser", () => {
    setVoiceChatShown("a", "column", true);
    expect(chatShown(useVoiceChatState.getState(), "b", "column")).toBe(true);
    expect(items.get("gelabber.voiceChat.open")).toBe("1");
    setVoiceChatShown("b", "column", false);
    expect(chatShown(useVoiceChatState.getState(), "a", "column")).toBe(false);
    expect(items.has("gelabber.voiceChat.open")).toBe(false);
  });

  it("remembers the calls of conversations apart (GEL-322)", () => {
    setVoiceChatShown("d1", "column", false, true);
    expect(useVoiceChatState.getState().openInCalls).toBe(false);
    expect(items.get("gelabber.voiceChat.closedInCalls")).toBe("1");
    setVoiceChatShown("a", "column", true);
    expect(useVoiceChatState.getState().openInCalls).toBe(false);
    setVoiceChatShown("d1", "column", true, true);
    expect(useVoiceChatState.getState().openInCalls).toBe(true);
    expect(items.has("gelabber.voiceChat.closedInCalls")).toBe(false);
  });

  it("covers the stage for one channel only, and forgets it", () => {
    setVoiceChatShown("a", "panel", true);
    const state = useVoiceChatState.getState();
    expect(chatShown(state, "a", "panel")).toBe(true);
    expect(chatShown(state, "b", "panel")).toBe(false);
    // A window made wide again does not open the column by that.
    expect(chatShown(state, "a", "column")).toBe(false);
    expect(items.size).toBe(0);
  });

  it("opens a remembered column closed where it would cover the stage", () => {
    setVoiceChatShown("a", "column", true);
    expect(chatShown(useVoiceChatState.getState(), "a", "panel")).toBe(false);
  });

  it("makes way in Kino and comes back after it", () => {
    setVoiceChatShown("a", "column", true);
    setVoiceChatKino(true);
    expect(chatShown(useVoiceChatState.getState(), "a", "column")).toBe(false);
    setVoiceChatKino(false);
    expect(chatShown(useVoiceChatState.getState(), "a", "column")).toBe(true);
  });

  it("starts as the browser remembers it", async () => {
    items.set("gelabber.voiceChat.open", "1");
    items.set("gelabber.voiceChat.width", "9999");
    vi.resetModules();
    const fresh = await import("./voiceChatState.ts");
    expect(fresh.useVoiceChatState.getState()).toMatchObject({
      open: true,
      width: CHAT_MAX,
    });
    items.clear();
    vi.resetModules();
    const blank = await import("./voiceChatState.ts");
    expect(blank.useVoiceChatState.getState()).toMatchObject({
      open: false,
      width: null,
    });
  });
});

describe("the chat's width", () => {
  it("is remembered between its limits; null is the default again", () => {
    setVoiceChatWidth(100);
    expect(useVoiceChatState.getState().width).toBe(CHAT_MIN);
    expect(items.get("gelabber.voiceChat.width")).toBe(String(CHAT_MIN));
    setVoiceChatWidth(412.4);
    expect(items.get("gelabber.voiceChat.width")).toBe("412");
    setVoiceChatWidth(null);
    expect(useVoiceChatState.getState().width).toBeNull();
    expect(items.has("gelabber.voiceChat.width")).toBe(false);
  });

  it("follows the keys of a window splitter on its left edge", () => {
    expect(chatEdgeKey("ArrowLeft", 340, 500)).toBe(356);
    expect(chatEdgeKey("ArrowRight", 340, 500)).toBe(324);
    expect(chatEdgeKey("ArrowLeft", 496, 500)).toBe(500);
    expect(chatEdgeKey("Home", 340, 500)).toBe(CHAT_MIN);
    expect(chatEdgeKey("End", 340, 500)).toBe(500);
    expect(chatEdgeKey("Enter", 340, 500)).toBe("close");
    expect(chatEdgeKey("a", 340, 500)).toBeNull();
  });

  it("has an edge only where it can move a key step (F23)", () => {
    expect(chatEdgeMoves(CHAT_MIN + 4)).toBe(false);
    expect(chatEdgeMoves(CHAT_MIN + 15)).toBe(false);
    expect(chatEdgeMoves(CHAT_MIN + 16)).toBe(true);
    expect(chatEdgeMoves(560)).toBe(true);
  });

  it("grows as the edge is dragged left, and closes well under the minimum", () => {
    expect(chatDragWidth(340, -60, 500)).toBe(400);
    expect(chatDragWidth(340, -400, 500)).toBe(500);
    expect(chatDragWidth(340, 100, 500)).toBe(CHAT_MIN);
    expect(chatDragWidth(340, 340 - CHAT_MIN + 61, 500)).toBe("close");
  });
});

describe("which conversation is in front", () => {
  it("is none on a voice channel whose chat is closed", () => {
    expect(viewedConversation({ channelId: "v", shown: false }, "v")).toBe(
      undefined,
    );
    expect(viewedConversation({ channelId: "v", shown: true }, "v")).toBe("v");
    // A text channel has no such page.
    expect(viewedConversation(null, "t")).toBe("t");
    expect(viewedConversation({ channelId: "v", shown: false }, "t")).toBe("t");
  });

  it("pops a message of the closed chat up over the stage, by its own switch", () => {
    const closed = { channelId: "v", shown: false };
    const on = { messageToasts: true, voiceChatPreview: true };
    expect(messagePopup(closed, "v", on)).toEqual({
      place: "stage",
      enabled: true,
    });
    expect(
      messagePopup(closed, "v", { ...on, voiceChatPreview: false }),
    ).toEqual({ place: "stage", enabled: false });
    // Another conversation's message is a toast, whatever the preview says.
    expect(
      messagePopup(closed, "t", { ...on, voiceChatPreview: false }),
    ).toEqual({ place: "toasts", enabled: true });
    expect(messagePopup(closed, "t", { ...on, messageToasts: false })).toEqual({
      place: "toasts",
      enabled: false,
    });
  });

  it("opens the chat that was asked for, once", () => {
    askForVoiceChat("v");
    expect(takeVoiceChatAsk("other")).toBe(false);
    expect(takeVoiceChatAsk("v")).toBe(true);
    expect(takeVoiceChatAsk("v")).toBe(false);
  });
});

describe("the preview over the stage", () => {
  // A toast of its own place (messages/toasts.ts `stage`).
  const preview = {
    stage: true,
    voiceChat: true,
    channelId: "v",
    serverId: "s",
    dm: false,
    channelLabel: "Sofa",
    author: "Ada",
    authorAvatar: null,
    mentioned: false,
    preview: "Hallo",
  };
  const show = (over: Partial<typeof preview> = {}) =>
    useMessageToasts.getState().push({ ...preview, ...over });
  const shown = () =>
    useMessageToasts.getState().toasts.filter((toast) => toast.stage);
  beforeEach(() => {
    vi.useFakeTimers();
    clearMessageToasts();
  });
  afterEach(() => vi.useRealTimers());

  it("stays as long as a toast and goes by itself", () => {
    setVoiceChatPage({ channelId: "v", shown: false });
    show();
    vi.advanceTimersByTime(TOAST_HOLD_MS - 1);
    expect(shown()).toMatchObject([{ preview: "Hallo" }]);
    vi.advanceTimersByTime(1);
    expect(shown()).toEqual([]);
  });

  it("counts from the newest message", () => {
    setVoiceChatPage({ channelId: "v", shown: false });
    show();
    vi.advanceTimersByTime(TOAST_HOLD_MS - 1);
    show({ preview: "Noch da?" });
    vi.advanceTimersByTime(TOAST_HOLD_MS - 1);
    expect(shown()).toMatchObject([{ preview: "Noch da?" }]);
  });

  it("goes when the chat opens or the page is left", () => {
    setVoiceChatPage({ channelId: "v", shown: false });
    show();
    setVoiceChatPage({ channelId: "v", shown: true });
    expect(shown()).toEqual([]);
    setVoiceChatPage({ channelId: "v", shown: false });
    show();
    setVoiceChatPage(null);
    expect(shown()).toEqual([]);
  });
});

// Design review F8.
describe("the chat's keys", () => {
  const key = (key: string, more: Partial<KeyboardEvent> = {}) => ({
    key,
    code: key === "c" ? "KeyC" : key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    defaultPrevented: false,
    ...more,
  });

  it("shows and hides the chat with C alone", () => {
    expect(chatKey(key("c"), null)).toBe(true);
    expect(chatKey(key("C"), null)).toBe(true);
    expect(chatKey(key("c", { ctrlKey: true }), null)).toBe(false);
    expect(chatKey(key("c", { metaKey: true }), null)).toBe(false);
    expect(chatKey(key("c", { repeat: true }), null)).toBe(false);
    expect(chatKey(key("c", { defaultPrevented: true }), null)).toBe(false);
    // A key push-to-talk holds stays push-to-talk.
    expect(chatKey(key("c"), "KeyC")).toBe(false);
    expect(chatKey(key("k"), null)).toBe(false);
  });

  it("leaves the composer with Esc only while it is empty", () => {
    expect(composerEscape(key("Escape"), { empty: true })).toBe(true);
    expect(composerEscape(key("Escape"), { empty: false })).toBe(false);
    expect(composerEscape(key("Escape"), null)).toBe(false);
    // The composer closed its reply or note with it first.
    expect(
      composerEscape(key("Escape", { defaultPrevented: true }), {
        empty: true,
      }),
    ).toBe(false);
    expect(
      composerEscape(key("Escape", { shiftKey: true }), { empty: true }),
    ).toBe(false);
  });
});
