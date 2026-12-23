// In-app toasts for chat creates in a channel the tab is not looking at.

import { create } from "zustand";

import type { EventNews } from "../events/notices.ts";
import type { RequestNotice } from "../friends/notices.ts";
import {
  MENTION_HOLD_MS,
  TOAST_HOLD_MS,
  TOAST_MAX,
  stackOnto,
  type StackableToast,
} from "./notify.ts";

export type MessageToast = {
  id: number;
  channelId: string;
  serverId: string;
  dm: boolean;
  channelLabel: string;
  author: string;
  /** The author's account id, which picks the initials' tint. */
  authorId?: string | null;
  /** The author's picture, if they have one. */
  authorAvatar?: string | null;
  /** Behind a content notice not confirmed yet (GEL-264): `author` says only
   * that there is a message, so there is no picture. */
  hidden?: boolean;
  /** The message mentions the user. */
  mentioned?: boolean;
  /** From a voice channel's chat: opening it opens the chat there. */
  voiceChat?: boolean;
  /** An official message from the operators (GEL-191): opening it opens
   * their page, `/d/operator`, not a direct message's. */
  operator?: boolean;
  /** Shown over the stage of its voice channel, whose page is open with
   * the chat closed (VoiceChat.tsx), not with the other toasts. It holds,
   * counts and leaves as they do. */
  stage?: boolean;
  preview: string;
  /** Someone went live (liveNotices.ts): who, in which voice channel. Only
   * Lives in channels I may join get a notice. */
  live?: { userId: string; voice: string };
  /** A friend or message request, or the acceptance of one (GEL-242):
   * `preview` says it, and the popup offers to accept or view it. */
  request?: RequestNotice;
  /** New requests to join `serverId` (GEL-146), or the decline of one's own
   * (GEL-150): `preview` says it, and the popup leads to the queue or to
   * one's own requests. */
  joinRequests?: "queue" | "own";
  /** News of an event of `serverId` the user is going to (GEL-280):
   * `preview` says it. The popup of a start leads into its voice channel,
   * the others to the server's overview. */
  event?: { news: EventNews; channelId: string; voice: string };
  /** Reactions to one of the account's messages (GEL-231) or the reminder
   * of a saved one (GEL-120): `by` is whose picture it shows. Opening it
   * opens the conversation at the message. It neither stacks with nor
   * replaces the popup of the conversation's messages. */
  about?: { kind: "reaction" | "reminder"; message: string; by: string };
  count: number;
  at: number;
};

/** Why a toast is held on screen: the pointer is on it, or focus is in it. */
export type MessageToastHold = "hover" | "focus";

type MessageToastState = {
  toasts: MessageToast[];
  push: (input: Omit<MessageToast, "id" | "count" | "at">) => void;
  dismiss: (id: number) => void;
  /** Stops the countdown while someone reads or uses the toast. */
  hold: (id: number, reason: MessageToastHold) => void;
  /** Resumes it once nothing holds the toast any more. */
  release: (id: number, reason: MessageToastHold) => void;
};

export const EVENT_START_HOLD_MS = 60_000;

/** Back from a hold, there is always a moment left to finish reading. */
export const RELEASE_MIN_MS = 1500;

/** What a toast stacks onto and replaces: one of its conversation, or of
 * the same message's reactions or reminder. */
const stackKey = ({
  channelId,
  about,
}: Pick<MessageToast, "channelId" | "about">) =>
  about ? `${about.kind}:${about.message}` : channelId;

let nextId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();
const deadlines = new Map<number, number>();
const holds = new Map<
  number,
  { reasons: Set<MessageToastHold>; left: number }
>();

function clearTimer(id: number): void {
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }
}

function schedule(id: number, ms = TOAST_HOLD_MS): void {
  clearTimer(id);
  // A held toast that gets news counts down from the full time once let go.
  const held = holds.get(id);
  if (held) {
    held.left = Math.max(held.left, ms);
    return;
  }
  deadlines.set(id, Date.now() + ms);
  timers.set(
    id,
    setTimeout(() => {
      useMessageToasts.getState().dismiss(id);
    }, ms),
  );
}

/** How long a toast stays: one that mentions me (GEL-217), a reminder and
 * news of an event twice as long, the start of an event a minute, as its
 * button leads to the others. */
function holdFor(
  toast: Pick<MessageToast, "mentioned" | "about" | "event">,
): number {
  if (toast.event?.news === "started") return EVENT_START_HOLD_MS;
  return toast.event || toast.mentioned || toast.about?.kind === "reminder"
    ? MENTION_HOLD_MS
    : TOAST_HOLD_MS;
}

export const useMessageToasts = create<MessageToastState>((set, get) => ({
  toasts: [],
  push: (input) => {
    const now = Date.now();
    const stacked = stackOnto(
      get().toasts.map((row): StackableToast => ({
        id: row.id,
        channelId: stackKey(row),
        at: row.at,
        count: row.count,
      })),
      stackKey(input),
      now,
    );
    if (stacked) {
      set((state) => ({
        toasts: state.toasts.map((row) =>
          row.id === stacked.id
            ? {
                ...row,
                ...input,
                live: input.live,
                count: row.count + 1,
                at: now,
              }
            : row,
        ),
      }));
      schedule(stacked.id, holdFor(input));
      return;
    }
    const id = nextId++;
    set((state) => ({
      toasts: [
        ...state.toasts.filter((row) => stackKey(row) !== stackKey(input)),
        { ...input, id, count: 1, at: now },
      ].slice(-TOAST_MAX),
    }));
    schedule(id, holdFor(input));
  },
  dismiss: (id) => {
    clearTimer(id);
    deadlines.delete(id);
    holds.delete(id);
    set((state) => ({ toasts: state.toasts.filter((row) => row.id !== id) }));
  },
  hold: (id, reason) => {
    if (!get().toasts.some((row) => row.id === id)) return;
    const held = holds.get(id);
    if (held) {
      held.reasons.add(reason);
      return;
    }
    clearTimer(id);
    holds.set(id, {
      reasons: new Set([reason]),
      left: (deadlines.get(id) ?? Date.now()) - Date.now(),
    });
  },
  release: (id, reason) => {
    const held = holds.get(id);
    if (!held || !held.reasons.delete(reason) || held.reasons.size > 0) return;
    holds.delete(id);
    schedule(id, Math.max(held.left, RELEASE_MIN_MS));
  },
}));

/** The previews over a stage go, but for the one of `keep`: the voice
 * channel on the page whose chat is closed. */
export function dismissStageToasts(keep: string | null): void {
  for (const row of useMessageToasts.getState().toasts)
    if (row.stage && row.channelId !== keep)
      useMessageToasts.getState().dismiss(row.id);
}

export function clearMessageToasts(): void {
  for (const id of timers.keys()) clearTimer(id);
  deadlines.clear();
  holds.clear();
  useMessageToasts.setState({ toasts: [] });
}

export function resetMessageToastsForTests(): void {
  clearMessageToasts();
}
