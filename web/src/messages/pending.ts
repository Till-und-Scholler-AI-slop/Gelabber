// Optimistic sends and failed attempts, keyed by channel. Live outside the query
// cache so an in-flight GET cannot wipe a row the user already sees.

import { create } from "zustand";

import { stampHolds, takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { GifPick } from "../gifs/api.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

import {
  storedSends,
  storeSend,
  unstoreSend,
  type StoredSend,
} from "./outbox.ts";
import type { Message, Reply } from "./types.ts";
import { fileLabel } from "./voiceMessage.ts";

/** Stable empty list so a Zustand selector does not return a new `[]` every
 *  time a channel has no in-flight send (that looped MessagePane on mount). */
export const nonePending: Message[] = [];

export type SendStage = "presign" | "upload" | "bind";
/**
 * Where a send stands (GEL-306):
 * - `sending`: a request is on its way;
 * - `queued`: not sent only because the connection is missing; it goes by
 *   itself, in creation order per channel, with the same nonce;
 * - `failed`: the server refused it, or it cannot go by itself.
 */
export type SendStatus = "sending" | "queued" | "failed";
export type SendAttempt = {
  id: string;
  channelId: string;
  stamp: ScopeStamp;
  content: string;
  files: File[];
  gif?: GifPick;
  /** The answered message, kept for a retry. */
  reply?: Reply;
  /** The reply mentions the original's author (GEL-228). */
  replyMention: boolean;
  /** Epoch ms of the first try: queued sends go in this order. */
  createdAt: number;
  status: SendStatus;
  stage: SendStage;
  error?: string;
  /** A failed send offers "Erneut senden": not where the same send would
   * fail again (GEL-216). */
  retry: boolean;
  /** Ids of the files already uploaded, in order: a retry goes on after them. */
  uploadedIds: string[];
  /** How often its upload broke off while connected (GEL-307). Not kept
   *  over a reload, which loses the files. */
  uploadBreaks: number;
  controller: AbortController;
};

/** Files of the send are still missing on the server: until then it can be
 *  stopped. Once they are up the message itself goes, which cannot. */
export function isUploading(attempt: SendAttempt): boolean {
  return (
    attempt.status !== "failed" &&
    attempt.uploadedIds.length < attempt.files.length
  );
}

/** The sender's own copies of pictures just sent, by the id the server gave
 *  them (GEL-1022): shown in place of the original, which would be downloaded,
 *  until the thumbnail shows. Released then, on leaving the channel, and at
 *  the latest after COPY_KEPT_MS. */
const copies = new Map<
  string,
  { url: string; channelId: string; timer: ReturnType<typeof setTimeout> }
>();
const COPY_KEPT_MS = 60_000;

export function localCopy(attachmentId: string): string | undefined {
  return copies.get(attachmentId)?.url;
}

export function releaseCopy(attachmentId: string): void {
  const copy = copies.get(attachmentId);
  if (!copy) return;
  clearTimeout(copy.timer);
  copies.delete(attachmentId);
  // A row the page has not taken over still shows it, and releases it.
  const rows = usePendingMessages.getState().byChannel[copy.channelId] ?? [];
  const shown = rows.some((row) =>
    row.attachments.some(({ preview_url }) => preview_url === copy.url),
  );
  if (!shown) URL.revokeObjectURL(copy.url);
}

function releaseCopies(channelId?: string): void {
  for (const [id, copy] of copies)
    if (channelId === undefined || copy.channelId === channelId)
      releaseCopy(id);
}

/** Takes over the previews of `sent`, now that it is `message`. */
function keepCopies(channelId: string, sent: Message, message: Message): void {
  message.attachments.forEach(({ id, thumbnail, animated }, index) => {
    const url = sent.attachments[index]?.preview_url;
    if (!url?.startsWith("blob:") || thumbnail || animated) return;
    const timer = setTimeout(() => releaseCopy(id), COPY_KEPT_MS);
    copies.set(id, { url, channelId, timer });
  });
}

function revoke(message: Message): void {
  for (const { id, preview_url } of message.attachments) {
    if (preview_url?.startsWith("blob:") && preview_url !== localCopy(id))
      URL.revokeObjectURL(preview_url);
  }
}

/** Mounted message panes per channel. Only a pane drops a confirmed row once
 *  its page has it, so off screen nothing would ever release that row. */
const displayed = new Map<string, number>();

type PendingState = {
  attempts: Record<string, SendAttempt>;
  byChannel: Record<string, Message[]>;
};

export const usePendingMessages = create<PendingState>(() => ({
  byChannel: {},
  attempts: {},
}));

/** A pane shows the overlay; leaving drops its confirmed rows and previews.
 *  Unsent and failed `tmp:` rows stay with their recoverable attempts. */
export function displayPending(channelId: string): () => void {
  displayed.set(channelId, (displayed.get(channelId) ?? 0) + 1);
  return () => {
    const count = (displayed.get(channelId) ?? 1) - 1;
    if (count > 0) {
      displayed.set(channelId, count);
      return;
    }
    displayed.delete(channelId);
    for (const row of usePendingMessages.getState().byChannel[channelId] ?? [])
      if (!row.id.startsWith("tmp:")) removePending(channelId, row.id);
    releaseCopies(channelId);
  };
}

/** Per-file progress of an optimistic row. */
export function markUpload(
  channelId: string,
  id: string,
  index: number,
  state: "waiting" | "uploading" | "done",
  progress?: number,
): void {
  usePendingMessages.setState((pending) => {
    const rows = pending.byChannel[channelId];
    if (!rows?.some((row) => row.id === id)) return pending;
    return {
      byChannel: {
        ...pending.byChannel,
        [channelId]: rows.map((row) =>
          row.id === id
            ? {
                ...row,
                attachments: row.attachments.map((attachment, i) =>
                  i === index
                    ? { ...attachment, upload: state, progress }
                    : attachment,
                ),
              }
            : row,
        ),
      },
    };
  });
}

/** The row's files that were going up wait again. */
export function pauseUploads(channelId: string, id: string): void {
  const row = usePendingMessages
    .getState()
    .byChannel[channelId]?.find((row) => row.id === id);
  row?.attachments.forEach(({ upload }, index) => {
    if (upload === "uploading") markUpload(channelId, id, index, "waiting");
  });
}

export function addPending(channelId: string, message: Message): void {
  usePendingMessages.setState((state) => ({
    byChannel: {
      ...state.byChannel,
      [channelId]: [...(state.byChannel[channelId] ?? []), message],
    },
  }));
}

/** Swap the `tmp:` row for the server message — same overlay, new id. */
export function confirmPending(
  channelId: string,
  tmpId: string,
  message: Message,
): void {
  const sent = usePendingMessages
    .getState()
    .byChannel[channelId]?.find((row) => row.id === tmpId);
  if (sent && displayed.has(channelId)) keepCopies(channelId, sent, message);
  usePendingMessages.setState((state) => ({
    byChannel: {
      ...state.byChannel,
      [channelId]: (state.byChannel[channelId] ?? []).flatMap((row) => {
        if (row.id !== tmpId) return [row];
        // Nobody sees it; the page or the next read shows the server row.
        if (!displayed.has(channelId)) {
          revoke(row);
          return [];
        }
        return [
          {
            ...message,
            attachments: message.attachments.map((attachment, index) => ({
              ...attachment,
              preview_url: row.attachments[index]?.preview_url,
            })),
          },
        ];
      }),
    },
  }));
}

export function removePending(channelId: string, id: string): void {
  const row = usePendingMessages
    .getState()
    .byChannel[channelId]?.find((m) => m.id === id);
  if (row) revoke(row);
  usePendingMessages.setState((state) => ({
    byChannel: {
      ...state.byChannel,
      [channelId]: (state.byChannel[channelId] ?? []).filter(
        (m) => m.id !== id,
      ),
    },
  }));
}

/** The nonce a send carries: the uuid of its `tmp:` attempt id (#355). */
export function attemptNonce(id: string): string {
  return id.slice("tmp:".length);
}

/** Sends whose live event came before the POST answer, by attempt id. */
const echoed = new Map<string, Message>();

/**
 * A created message arrived live (#355). When it is one's own and names a
 * send attempt of this device, the server row takes over from the `tmp:` row
 * now, as it lands in the page, so the two never show side by side while
 * the POST answer is still on its way: both carry the server id, and
 * `visibleMessages` shows that id once. An attempt that is not sending any
 * more (its answer was lost) is settled: it was saved.
 */
export function confirmEcho(
  channelId: string,
  userId: string,
  message: Message,
): void {
  if (!message.nonce || message.author.id !== userId) return;
  const id = `tmp:${message.nonce}`;
  const attempt = usePendingMessages.getState().attempts[id];
  if (attempt?.channelId !== channelId || attempt.stamp.userId !== userId)
    return;
  confirmPending(channelId, id, message);
  if (attempt.status === "sending") echoed.set(id, message);
  else {
    forgetAttempt(id);
    settleAttempt(id, { message });
  }
}

/** The live copy of a send still waiting for its POST answer, taken once. */
export function takeEcho(id: string): Message | undefined {
  const message = echoed.get(id);
  echoed.delete(id);
  return message;
}

/** Sends waiting in the queue, by attempt id: what their `sendMessageAttempt`
 *  waits for. */
const waiting = new Map<
  string,
  {
    promise: Promise<Message>;
    resolve: (message: Message) => void;
    reject: (error: unknown) => void;
  }
>();

/** Settles once the queued attempt is sent, refused, cancelled or dropped. */
export function awaitAttempt(id: string): Promise<Message> {
  const known = waiting.get(id);
  if (known) return known.promise;
  let resolve!: (message: Message) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<Message>((ok, fail) => {
    resolve = ok;
    reject = fail;
  });
  waiting.set(id, { promise, resolve, reject });
  return promise;
}

export function settleAttempt(
  id: string,
  outcome: { message: Message } | { error: unknown },
): void {
  const waiter = waiting.get(id);
  if (!waiter) return;
  waiting.delete(id);
  if ("message" in outcome) waiter.resolve(outcome.message);
  else waiter.reject(outcome.error);
}

const dropped = () => new DOMException("Send cancelled", "AbortError");

/** Drop every in-flight optimistic row. Account switches must not keep them. */
export function resetPendingMessages(): void {
  for (const id of [...waiting.keys()]) settleAttempt(id, { error: dropped() });
  echoed.clear();
  const state = usePendingMessages.getState();
  for (const attempt of Object.values(state.attempts))
    attempt.controller.abort();
  for (const rows of Object.values(state.byChannel))
    for (const row of rows) revoke(row);
  usePendingMessages.setState({ byChannel: {}, attempts: {} });
  releaseCopies();
}

/** Keeps the attempt, and on this device until it is sent or dropped. */
export function saveAttempt(attempt: SendAttempt): void {
  usePendingMessages.setState((state) => ({
    attempts: { ...state.attempts, [attempt.id]: attempt },
  }));
  if (stampHolds(attempt.stamp))
    storeSend(attempt.stamp.userId, {
      id: attempt.id,
      channelId: attempt.channelId,
      content: attempt.content,
      gif: attempt.gif,
      reply: attempt.reply,
      replyMention: attempt.replyMention,
      createdAt: attempt.createdAt,
      status: attempt.status,
      stage: attempt.stage,
      error: attempt.error,
      retry: attempt.retry,
      files: attempt.files.map(fileLabel),
    });
}

/** Whether the account has a message that is not sent yet, also one another
 *  tab of this browser keeps: signing out drops them all. */
export function hasUnsent(userId: string): boolean {
  return (
    Object.keys(usePendingMessages.getState().attempts).length > 0 ||
    storedSends(userId).length > 0
  );
}

/** "Verwerfen", and "Abbrechen" of a queued send: nothing more is sent. */
export function discardAttempt(id: string): void {
  const attempt = usePendingMessages.getState().attempts[id];
  if (!attempt || attempt.status === "sending") return;
  removePending(attempt.channelId, id);
  forgetAttempt(id);
  settleAttempt(id, { error: dropped() });
}

/** "Abbrechen" while files go up (GEL-307): the send ends as failed, with
 *  everything it holds, and the stopped attempt comes back. Nothing when
 *  its files are up already. */
export function stopUpload(id: string): SendAttempt | undefined {
  const attempt = usePendingMessages.getState().attempts[id];
  if (!attempt || !isUploading(attempt)) return undefined;
  attempt.controller.abort();
  const stopped: SendAttempt = {
    ...attempt,
    status: "failed",
    error: translate(chat, "upload.aborted"),
    retry: true,
    controller: new AbortController(),
  };
  saveAttempt(stopped);
  pauseUploads(attempt.channelId, id);
  settleAttempt(id, { error: dropped() });
  return stopped;
}

export function forgetAttempt(id: string): void {
  const attempt = usePendingMessages.getState().attempts[id];
  if (!attempt) return;
  usePendingMessages.setState((state) => {
    const attempts = { ...state.attempts };
    delete attempts[id];
    return { attempts };
  });
  if (stampHolds(attempt.stamp)) unstoreSend(attempt.stamp.userId, id);
}

/** A stored send as it comes back after a reload (GEL-306): what was on its
 *  way is queued again, with the same nonce; one whose files are lost
 *  cannot go by itself. */
function restoredState(
  send: StoredSend,
): Pick<SendAttempt, "status" | "error" | "retry"> {
  if (send.files.length > 0) {
    const lost = translate(chat, "send.filesLost", {
      names: send.files.join(", "),
    });
    return {
      status: "failed",
      error: [send.error, lost].filter(Boolean).join(" "),
      retry: false,
    };
  }
  if (send.status === "sending" || send.status === "queued")
    return { status: "queued", error: undefined, retry: false };
  return { status: send.status, error: send.error, retry: send.retry };
}

/** The signed-in account's stored sends come back, rows and all. */
export function restorePendingMessages(): void {
  const stamp = takeStamp();
  const user = useSession.getState().user;
  if (!stamp || user?.id !== stamp.userId) return;
  const author = { id: user.id, name: user.name, avatar_url: user.avatar_url };
  for (const send of storedSends(stamp.userId)) {
    if (usePendingMessages.getState().attempts[send.id]) continue;
    addPending(send.channelId, {
      id: send.id,
      channel_id: send.channelId,
      author,
      content: send.content,
      created_at: new Date(send.createdAt).toISOString(),
      edited_at: null,
      attachments: [],
      gif: send.gif?.gif ?? null,
      reply: send.reply ?? null,
      reactions: [],
      mentions: [],
      mention_everyone: false,
    });
    saveAttempt({
      id: send.id,
      channelId: send.channelId,
      stamp,
      content: send.content,
      files: [],
      gif: send.gif,
      reply: send.reply,
      replyMention: send.replyMention,
      createdAt: send.createdAt,
      stage: send.files.length > 0 ? send.stage : "bind",
      uploadedIds: [],
      uploadBreaks: 0,
      controller: new AbortController(),
      ...restoredState(send),
    });
  }
}
