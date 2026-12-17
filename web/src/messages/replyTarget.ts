// The message the composer of a channel answers (issue #251). The row's
// "Antworten" button and the composer live in different subtrees.

import { create } from "zustand";

import type { Message } from "./types.ts";

/** What the composer answers, and whether the answer mentions the
 *  original's author like an @mention (GEL-228). */
export type ReplyTarget = { message: Message; notify: boolean };

type ReplyTargetState = {
  byChannel: Record<string, ReplyTarget>;
  set: (channelId: string, target: ReplyTarget | null) => void;
};

export const useReplyTargets = create<ReplyTargetState>((set) => ({
  byChannel: {},
  set: (channelId, target) =>
    set((state) => {
      const byChannel = { ...state.byChannel };
      if (target) byChannel[channelId] = target;
      else delete byChannel[channelId];
      return { byChannel };
    }),
}));

export function useReplyTarget(channelId: string): ReplyTarget | undefined {
  return useReplyTargets((state) => state.byChannel[channelId]);
}

/** Answer `message`; Shift+click on "Antworten" starts with `notify` off. */
export function setReplyTarget(
  channelId: string,
  message: Message | null,
  notify = true,
): void {
  useReplyTargets
    .getState()
    .set(channelId, message ? { message, notify } : null);
}

/** The switch in the reply bar. */
export function setReplyNotify(channelId: string, notify: boolean): void {
  const state = useReplyTargets.getState();
  const target = state.byChannel[channelId];
  if (target) state.set(channelId, { ...target, notify });
}

/** An edit or delete of the answered message reaches the composer bar
 *  too: an edit shows there, a delete ends the reply. */
export function refreshReplyTarget(
  channelId: string,
  id: string,
  original: Message | null,
): void {
  const state = useReplyTargets.getState();
  const target = state.byChannel[channelId];
  if (target?.message.id !== id) return;
  state.set(channelId, original ? { ...target, message: original } : null);
}

/** Account switch: a reply target must not follow into another account. */
export function resetReplyTargets(): void {
  useReplyTargets.setState({ byChannel: {} });
}
