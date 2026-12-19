// The edits open in a conversation, by message id. They live outside the
// rows: a row scrolled out of the virtual list's overscan unmounts, and would
// take the editor and what was typed in it along.

import { create } from "zustand";

import { scopeGeneration } from "../auth/scope.ts";
import {
  fromWire,
  type LinkedChannel,
  type MentionMember,
} from "../messages/mentions.ts";
import type { ServerEmoji } from "../servers/types.ts";
import { NO_FILE_EDIT, type FileEdit } from "../messages/api.ts";
import type { MessageEdit } from "../messages/queries.ts";
import { asGif, type Message } from "../messages/types.ts";

type EditDraft = {
  channelId: string;
  text: string;
  /** What becomes of the message's files when it is saved. */
  files?: FileEdit;
};

type EditDraftState = {
  byMessage: Record<string, EditDraft>;
  /** The message whose editor takes the keyboard when it is next drawn. */
  focus: string | null;
};

export const useEditDrafts = create<EditDraftState>(() => ({
  byMessage: {},
  focus: null,
}));

/** The text of the message's open edit; undefined while it is not edited. */
export function useEditDraft(messageId: string): string | undefined {
  return useEditDrafts((state) => state.byMessage[messageId]?.text);
}

/** What the message's open edit does to its files. */
export function useFileEdit(messageId: string): FileEdit {
  return useEditDrafts(
    (state) => state.byMessage[messageId]?.files ?? NO_FILE_EDIT,
  );
}

/** Says what the message's open edit does to its files. */
export function setFileEdit(messageId: string, files: FileEdit): void {
  useEditDrafts.setState((state) => {
    const draft = state.byMessage[messageId];
    if (!draft) return state;
    return {
      byMessage: { ...state.byMessage, [messageId]: { ...draft, files } },
    };
  });
}

/** Whether a message is being edited. */
export function hasOpenEdits(): boolean {
  return Object.keys(useEditDrafts.getState().byMessage).length > 0;
}

/** Opens the message's edit or updates its text; null closes it. */
export function setEditDraft(
  channelId: string,
  messageId: string,
  text: string | null,
): void {
  useEditDrafts.setState((state) => {
    const byMessage = { ...state.byMessage };
    if (text === null) delete byMessage[messageId];
    else byMessage[messageId] = { ...byMessage[messageId], channelId, text };
    const closed = text === null && state.focus === messageId;
    return { byMessage, focus: closed ? null : state.focus };
  });
}

/** Whether an edit can change the message's text: not where it is a GIF
 *  alone, a voice message, a poll or a line the server wrote. */
export function hasText(message: Message): boolean {
  return (
    !message.poll &&
    !message.system &&
    !message.forward &&
    (message.content !== "" ||
      !(asGif(message.gif) || message.attachments.some((file) => file.voice)))
  );
}

/** The newest message `meId` may edit: own, sent, with text to
 *  change. */
export function lastEditable(
  items: readonly Message[],
  meId: string | undefined,
): Message | undefined {
  if (!meId) return undefined;
  return items.findLast(
    (message) =>
      message.author.id === meId &&
      !message.id.startsWith("tmp:") &&
      hasText(message),
  );
}

/** Opens the message's edit from outside its row and, unless `focus` is
 *  false, gives it the keyboard. An edit that is already open keeps its
 *  text. */
export function openEdit(
  channelId: string,
  messageId: string,
  text: string,
  focus = true,
): void {
  useEditDrafts.setState((state) => ({
    byMessage: { [messageId]: { channelId, text }, ...state.byMessage },
    focus: focus ? messageId : state.focus,
  }));
}

/** True once after `openEdit(…, messageId, …)`: the row's editor takes the
 *  keyboard. */
export function takeEditFocus(messageId: string): boolean {
  if (useEditDrafts.getState().focus !== messageId) return false;
  useEditDrafts.setState({ focus: null });
  return true;
}

/** Opens the edit of the last message `meId` may edit, its mentions,
 *  channels and the server's `emoji` readable; returns its id, or null when
 *  there is none. */
export function editLast(
  channelId: string,
  items: readonly Message[],
  meId: string | undefined,
  members: readonly MentionMember[],
  roles: readonly MentionMember[] = [],
  channels: readonly LinkedChannel[] = [],
  emoji: readonly ServerEmoji[] = [],
): string | null {
  const message = lastEditable(items, meId);
  if (!message) return null;
  openEdit(
    channelId,
    message.id,
    fromWire(message.content, members, roles, channels, emoji),
  );
  return message.id;
}

/** The conversation was left: its open edits close. */
export function clearEditDrafts(channelId: string): void {
  useEditDrafts.setState((state) => ({
    byMessage: Object.fromEntries(
      Object.entries(state.byMessage).filter(
        ([, draft]) => draft.channelId !== channelId,
      ),
    ),
    focus:
      state.focus && state.byMessage[state.focus]?.channelId === channelId
        ? null
        : state.focus,
  }));
}

/** Account switch: an open edit must not follow into another account. */
export function resetEditDrafts(): void {
  useEditDrafts.setState({ byMessage: {}, focus: null });
}

type EditMutation = {
  mutateAsync: (input: MessageEdit) => Promise<unknown>;
};

/**
 * A row's save, with `failed` run if the server turns it down. Not a per-call
 * onError: one mutation serves every row, and TanStack hands that only to
 * its latest call, so a second save would drop the first one's recovery.
 */
export function saveEdit(edit: EditMutation, id: string) {
  return (
    content: string,
    failed: () => void,
    files: FileEdit = NO_FILE_EDIT,
  ): void => {
    // A save that fails after an account switch stays closed: reopening it
    // would show the old account's text to the next one.
    const generation = scopeGeneration();
    void edit.mutateAsync({ id, content, files }).catch(() => {
      if (scopeGeneration() === generation) failed();
    });
  };
}
