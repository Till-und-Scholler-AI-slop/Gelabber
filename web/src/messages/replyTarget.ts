// The message the composer of a channel answers (issue #251). It belongs to
// the channel's draft (drafts.ts), so it lives and is stored with the text
// (GEL-342). The row's "Antworten" button and the composer live in different
// subtrees.

import { useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";

import { ApiError } from "../api/client.ts";
import { currentUserId, scopeGeneration, useUserId } from "../auth/scope.ts";
import {
  loadDraft,
  saveDraft,
  subscribeDrafts,
  type ReplyTarget,
} from "./drafts.ts";
import { messageContext } from "./search.ts";
import { replyTo, type Message } from "./types.ts";

export function useReplyTarget(channelId: string): ReplyTarget | undefined {
  const userId = useUserId();
  const target = () =>
    userId ? loadDraft(userId, channelId).reply : undefined;
  return useSyncExternalStore(subscribeDrafts, target, target);
}

function save(
  userId: string,
  channelId: string,
  reply: ReplyTarget | undefined,
): void {
  saveDraft(userId, channelId, { ...loadDraft(userId, channelId), reply });
}

/** Answer `message`; Shift+click on "Antworten" starts with `notify` off. */
export function setReplyTarget(
  channelId: string,
  message: Message | null,
  notify = true,
): void {
  const userId = currentUserId();
  if (!userId) return;
  save(
    userId,
    channelId,
    message ? { original: replyTo(message), notify } : undefined,
  );
}

/** The switch in the reply bar. */
export function setReplyNotify(channelId: string, notify: boolean): void {
  const userId = currentUserId();
  const target = userId && loadDraft(userId, channelId).reply;
  if (target) save(userId, channelId, { ...target, notify });
}

/** An edit or delete of the answered message reaches the composer bar
 *  too: an edit shows there, a delete ends the reply. */
export function refreshReplyTarget(
  userId: string,
  channelId: string,
  id: string,
  original: Message | null,
): void {
  const target = loadDraft(userId, channelId).reply;
  if (target?.original.id !== id) return;
  save(
    userId,
    channelId,
    original
      ? { original: replyTo(original), notify: target.notify }
      : undefined,
  );
}

/** The server says the message is deleted, or not the reader's to see. */
const isGone = (error: unknown) =>
  error instanceof ApiError && (error.status === 404 || error.status === 403);

/** Asks the server for the original a stored draft answers. Until it says
 *  that the message is gone, the bar shows the stored name; without a
 *  connection that is until the connection is back. */
export function useReplyCheck(channelId: string): void {
  const userId = useUserId();
  const target = useReplyTarget(channelId);
  const id = target?.original.id ?? "";
  useQuery({
    queryKey: [
      "user",
      userId,
      scopeGeneration(),
      "reply-original",
      channelId,
      id,
    ],
    queryFn: async ({ signal }) => {
      let original: Message | null | undefined;
      try {
        const context = await messageContext(channelId, id, signal);
        original = context.messages.find((message) => message.id === id);
      } catch (error) {
        if (!isGone(error)) throw error;
        original = null;
      }
      // An edit or delete that came meanwhile is the newer word.
      if (
        original !== undefined &&
        loadDraft(userId, channelId).reply?.unchecked
      )
        refreshReplyTarget(userId, channelId, id, original);
      return null;
    },
    enabled: target?.unchecked === true,
  });
}
