// The chat of a voice channel, beside its stage (GEL-211): whether the
// column is open and how wide, remembered per browser like the sidebars
// (sidebarLayout.ts), and what the page has room for. The short preview of
// a new message over the stage while the chat is closed is a toast
// (messages/toasts.ts `stage`).

import { useEffect, useEffectEvent, useRef } from "react";
import { create } from "zustand";

import { dismissStageToasts } from "../messages/toasts.ts";
import { pushToTalkTakes } from "../voice/shortcuts.ts";
import { KEY_STEP } from "./sidebarLayout.ts";

export const CHAT_MIN = 272;
export const CHAT_DEFAULT = 340;
export const CHAT_MAX = 560;
/** The stage beside the chat keeps two of the room's cards in a row (two of
 * 200 with 12 between and 28 on each side, room.css). A window 1280 wide
 * with both sidebars at their defaults leaves 744: the stage at this
 * minimum and a chat of 276. */
export const STAGE_MIN = 468;
/** A busy stage keeps three cards in a row (3 × 200 + 2 × 12 + 2 × 28):
 * more than STAGE_BUSY_PEOPLE in the room, or a Live on stage (design
 * review F24, GEL-512). Where the page has no room for it beside the chat,
 * the chat folds the member list or covers the stage. */
export const STAGE_MIN_BUSY = 680;
export const STAGE_BUSY_PEOPLE = 6;

/** The stage's minimum beside the chat for a room of `people` (`live`:
 * someone in it is live). */
export function stageMin(people: number, live: boolean): number {
  return live || people > STAGE_BUSY_PEOPLE ? STAGE_MIN_BUSY : STAGE_MIN;
}
/** A drag this far below the minimum closes the chat. */
const CLOSE_BELOW = CHAT_MIN - 60;

const OPEN_KEY = "gelabber.voiceChat.open";
const CALL_CLOSED_KEY = "gelabber.voiceChat.closedInCalls";
const WIDTH_KEY = "gelabber.voiceChat.width";

type ChatState = {
  /** The column beside the stage is open, on every voice channel. */
  open: boolean;
  /** The same in the calls of conversations (GEL-322): their messages are
   * what the page is for, so they start open. */
  openInCalls: boolean;
  /** null: the default width. */
  width: number | null;
  /** Where the page has no room for a column the chat covers the stage:
   * the voice channel it does that for. Not remembered: a phone opens a
   * voice channel on its stage. */
  panel: string | null;
  /** Kino hides everything but the stage. */
  kino: boolean;
  /** How often the chat asked Kino to end: the stage owns Kino. */
  kinoLeaves: number;
  /** The voice channel on the page, and whether its chat shows. */
  page: { channelId: string; shown: boolean } | null;
  /** A voice channel whose chat was asked for before its page was there
   * (a toast, a notification). */
  asked: string | null;
};

function load(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function store(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* Storage can be blocked; the chat still opens for this tab. */
  }
}

function loadWidth(): number | null {
  const value = load(WIDTH_KEY);
  if (value === null) return null;
  const width = Number(value);
  return Number.isFinite(width) ? clampChatWidth(width) : null;
}

export function clampChatWidth(width: number, max = CHAT_MAX): number {
  return Math.round(Math.min(max, Math.max(CHAT_MIN, width)));
}

export const useVoiceChatState = create<ChatState>(() => ({
  open: load(OPEN_KEY) === "1",
  openInCalls: load(CALL_CLOSED_KEY) !== "1",
  width: loadWidth(),
  panel: null,
  kino: false,
  kinoLeaves: 0,
  page: null,
  asked: null,
}));

export type VoiceChatLayout =
  /** Beside the stage, `chat` wide; the edge moves it up to `max`. */
  | { mode: "column"; chat: number; max: number }
  /** In place of the stage, as wide as the page. */
  | { mode: "panel" };

/**
 * What a page `page` wide has room for: stage and chat side by side while
 * the stage keeps its minimum (`stage`, see `stageMin`) and the chat
 * CHAT_MIN, else the chat alone. The chosen width gives way to the stage.
 * The native app lays out the same (desktop/ui/src/screens/layout.rs).
 */
export function voiceChatLayout(
  page: number,
  chosen: number,
  stage: number = STAGE_MIN,
): VoiceChatLayout {
  if (page < stage + CHAT_MIN) return { mode: "panel" };
  const max = Math.min(CHAT_MAX, Math.round(page - stage));
  return { mode: "column", chat: clampChatWidth(chosen, max), max };
}

/** Whether the chat of `channelId` shows in this layout. */
export function chatShown(
  state: Pick<ChatState, "open" | "panel" | "kino">,
  channelId: string,
  mode: VoiceChatLayout["mode"],
): boolean {
  if (state.kino) return false;
  return mode === "column" ? state.open : state.panel === channelId;
}

export function setVoiceChatShown(
  channelId: string,
  mode: VoiceChatLayout["mode"],
  shown: boolean,
  conversation = false,
): void {
  if (mode === "panel") {
    useVoiceChatState.setState({ panel: shown ? channelId : null });
    return;
  }
  if (conversation) {
    useVoiceChatState.setState({ openInCalls: shown });
    store(CALL_CLOSED_KEY, shown ? null : "1");
    return;
  }
  if (useVoiceChatState.getState().open === shown) return;
  useVoiceChatState.setState({ open: shown });
  store(OPEN_KEY, shown ? "1" : null);
}

/** A width for the column; null goes back to the default. */
export function setVoiceChatWidth(width: number | null): void {
  const value = width === null ? null : clampChatWidth(width);
  if (useVoiceChatState.getState().width === value) return;
  useVoiceChatState.setState({ width: value });
  store(WIDTH_KEY, value === null ? null : String(value));
}

export function setVoiceChatKino(kino: boolean): void {
  if (useVoiceChatState.getState().kino !== kino)
    useVoiceChatState.setState({ kino });
}

/** Opening the chat in Kino ends Kino (design review F4): the stage that
 * owns it hears this through `useVoiceChatKinoLeave`. */
export function leaveVoiceChatKino(): void {
  if (useVoiceChatState.getState().kino)
    useVoiceChatState.setState((state) => ({
      kinoLeaves: state.kinoLeaves + 1,
    }));
}

/** The stage leaves Kino when the chat asks it to. */
export function useVoiceChatKinoLeave(leave: () => void): void {
  const leaves = useVoiceChatState((state) => state.kinoLeaves);
  const seen = useRef(leaves);
  const onLeave = useEffectEvent(leave);
  useEffect(() => {
    if (seen.current === leaves) return;
    seen.current = leaves;
    onLeave();
  }, [leaves]);
}

/** The voice channel's page says it is there and whether its chat shows;
 * null once it went. */
export function setVoiceChatPage(page: ChatState["page"]): void {
  const now = useVoiceChatState.getState().page;
  if (now?.channelId === page?.channelId && now?.shown === page?.shown) return;
  useVoiceChatState.setState((state) => ({
    page,
    panel: page && state.panel === page.channelId ? state.panel : null,
  }));
  // A preview is for the chat that is closed on the page.
  dismissStageToasts(page && !page.shown ? page.channelId : null);
}

/**
 * The conversation the route's channel puts in front of the user: a voice
 * channel whose chat is closed shows none, so its messages are announced
 * like those of any other channel.
 */
export function viewedConversation(
  page: ChatState["page"],
  routeChannelId: string | undefined,
): string | undefined {
  return page && page.channelId === routeChannelId && !page.shown
    ? undefined
    : routeChannelId;
}

export function useViewedConversation(
  routeChannelId: string | undefined,
): string | undefined {
  return useVoiceChatState((state) =>
    viewedConversation(state.page, routeChannelId),
  );
}

/**
 * Where a new message of `channelId` pops up, and which switch of the
 * settings decides it: on the page of that voice channel, with its chat
 * closed, the preview over the stage; anywhere else a toast.
 */
export function messagePopup(
  page: ChatState["page"],
  channelId: string,
  settings: { messageToasts: boolean; voiceChatPreview: boolean },
): { place: "stage" | "toasts"; enabled: boolean } {
  return page?.channelId === channelId && !page.shown
    ? { place: "stage", enabled: settings.voiceChatPreview }
    : { place: "toasts", enabled: settings.messageToasts };
}

/** Open the chat of this voice channel once its page is there. */
export function askForVoiceChat(channelId: string): void {
  useVoiceChatState.setState({ asked: channelId });
}

/** Whether the chat was asked for; the request is taken. */
export function takeVoiceChatAsk(channelId: string): boolean {
  if (useVoiceChatState.getState().asked !== channelId) return false;
  useVoiceChatState.setState({ asked: null });
  return true;
}

type ChatKeyEvent = Pick<
  KeyboardEvent,
  | "key"
  | "code"
  | "ctrlKey"
  | "metaKey"
  | "altKey"
  | "shiftKey"
  | "repeat"
  | "defaultPrevented"
> & { isComposing?: boolean };

const plainKey = (event: ChatKeyEvent): boolean =>
  !event.defaultPrevented &&
  !event.isComposing &&
  !event.ctrlKey &&
  !event.metaKey &&
  !event.altKey &&
  !event.shiftKey;

/** C shows or hides the chat on a voice channel's page, as K does Kino
 * (design review F8). Keys with Strg, Alt or ⌘ stay the shell's, and so
 * does a key push-to-talk holds. Text fields and open dialogs are the
 * caller's to check. */
export function chatKey(event: ChatKeyEvent, pttKey: string | null): boolean {
  if (!plainKey(event) || event.repeat || pushToTalkTakes(pttKey, event))
    return false;
  return event.key.toLowerCase() === "c";
}

/** Esc in the chat's empty composer: the way back to the stage. A draft,
 * a file or a reply the composer closes first keep it. */
export function composerEscape(
  event: ChatKeyEvent,
  composer: { empty: boolean } | null,
): boolean {
  return event.key === "Escape" && plainKey(event) && Boolean(composer?.empty);
}

/** What a key does on the chat's edge (the WAI-ARIA window splitter): the
 * new width, "close", or null for a key it leaves alone. The edge is the
 * chat's left one, so Left widens it. */
export function chatEdgeKey(
  key: string,
  width: number,
  max: number,
): number | "close" | null {
  if (key === "ArrowLeft") return clampChatWidth(width + KEY_STEP, max);
  if (key === "ArrowRight") return clampChatWidth(width - KEY_STEP, max);
  if (key === "Home") return CHAT_MIN;
  if (key === "End") return max;
  if (key === "Enter") return "close";
  return null;
}

/** Whether the chat's edge has room to move: a range under one key step
 * would show the resize cursor for a few pixels and close the chat on a
 * drag to the right (design review F23). The native app decides the same
 * (desktop/ui/src/screens/layout.rs `chat_edge_moves`). */
export function chatEdgeMoves(max: number): boolean {
  return max - CHAT_MIN >= KEY_STEP;
}

/** The width a drag asks for, or "close" once it goes well under the
 * minimum. `delta` is how far the pointer moved to the right. */
export function chatDragWidth(
  start: number,
  delta: number,
  max: number,
): number | "close" {
  const raw = start - delta;
  if (raw < CLOSE_BELOW) return "close";
  return clampChatWidth(raw, max);
}
