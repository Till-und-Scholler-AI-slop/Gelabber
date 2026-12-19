// TanStack Query layer for a channel's messages.
//
// Feel rule: a send lands in the pending overlay *before* the request
// leaves, so the row is on screen in the same frame (< 50 ms). An error
// drops that row (no ghost). Edit/delete patch the cache first and roll
// back on failure. History is an infinite query: first page = latest,
// `fetchNextPage` walks older via the id cursor.

import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
  infiniteQueryOptions,
  onlineManager,
  replaceEqualDeep,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { ApiError } from "../api/client.ts";
import { altTextOf } from "./altText.ts";
import { fileNameOf } from "./fileName.ts";
import { notifyDroppedMentions } from "./droppedMentions.ts";
import { fieldMessage } from "../auth/rules.ts";
import type { ReplyTarget } from "./drafts.ts";
import { refreshReplyTarget } from "./replyTarget.ts";
import { refreshBlocks } from "../blocks/queries.ts";
import { countRequestSend } from "../dms/queries.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  type ScopeStamp,
} from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { randomUuid } from "../lib/uuid.ts";
import { isPendingId } from "../servers/queries.ts";
import type { ProfileChange } from "../profile/changes.ts";
import type { GifPick } from "../gifs/api.ts";
import { refreshChatWorkflows } from "./readState.ts";
import { sendFailure, sendOutcome, uploadRetryHelps } from "./sendFailure.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import * as remote from "./api.ts";
import {
  applyMessageChanges,
  combineMessageChange,
  encodeCursor,
  olderCursor,
  refreshReplies,
  stampOlder,
  type MessageChange,
} from "./pages.ts";
import {
  addPending,
  attemptNonce,
  awaitAttempt,
  confirmEcho,
  confirmPending,
  markUpload,
  forgetAttempt,
  removePending,
  saveAttempt,
  settleAttempt,
  takeEcho,
  type SendAttempt,
  usePendingMessages,
} from "./pending.ts";
import {
  PAGE_SIZE,
  inferContentType,
  isImageType,
  normaliseContent,
} from "./rules.ts";
import type {
  Attachment,
  Message,
  MessageAuthor,
  MessagePage,
} from "./types.ts";
import { isMessage, reportMalformed } from "../api/wire.ts";
import { asPreviewList, asReply } from "./types.ts";

export const messageKeys = {
  channel: (userId: string, generation: number, channelId: string) =>
    ["user", userId, generation, "messages", channelId] as const,
};

/** Mentions asked for per page of the inbox (GEL-221). */
export const MENTION_PAGE_SIZE = 30;

/** The account's recent mentions, newest first, for the inbox (GEL-221).
 * Read again each time the inbox shows them: a mention that came in or
 * was read since counts at once. */
export function useMentions(enabled: boolean) {
  const userId = useSession((state) => state.user)?.id ?? "";
  const generation = scopeGeneration();
  return useInfiniteQuery({
    queryKey: ["user", userId, generation, "mentions"] as const,
    queryFn: ({ pageParam, signal }) =>
      remote.listMentions(
        { before: pageParam, limit: MENTION_PAGE_SIZE },
        signal,
      ),
    initialPageParam: undefined as number | undefined,
    getNextPageParam: (page) => page.next ?? undefined,
    enabled: userId.length > 0 && enabled,
    refetchOnMount: "always",
    retry: false,
  });
}

type Cache = InfiniteData<MessagePage, string | undefined>;

const STALE_MS = 30_000;

function tmpId(): string {
  return `tmp:${randomUuid()}`;
}

function now(): string {
  return new Date().toISOString();
}

type ReadChanges = { changes: Map<string, MessageChange>; manual: boolean };
const manualPatches = new WeakSet<QueryClient>();
const journals = new WeakMap<QueryClient, Map<string, ReadChanges>>();
type EntityScope = {
  scope: string;
  channels: Map<string, Map<string, MessageChange>>;
};
// Floors outlive a REST read so a stale page or a replayed event cannot
// overwrite a newer row or revive a delete. A channel with a cached query
// keeps its most recently touched rows; without one only compact tombstones
// remain, since delivery follows the commit and its next GET is never older
// than an event already seen.
export const ENTITY_LIMIT = 500;
const entities = new WeakMap<QueryClient, EntityScope>();
const entityCleanup = new WeakSet<QueryClient>();
function channelEntities(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
): Map<string, MessageChange> {
  if (!entityCleanup.has(client)) {
    entityCleanup.add(client);
    client.getQueryCache().subscribe((event) => {
      const state = entities.get(client);
      if (event.type !== "removed" || !state) return;
      // Scope is stored as a tuple; compare the current identity explicitly.
      const [owner, epoch] = JSON.parse(state.scope) as [string, number];
      if (!stampHolds({ userId: owner, generation: epoch })) {
        entities.delete(client);
        rowVersions.delete(client);
        return;
      }
      const key = event.query.queryKey;
      if (key[3] !== "messages" || key[1] !== owner || key[2] !== epoch) return;
      const rows = state.channels.get(String(key[4]));
      if (!rows) return;
      for (const [id, change] of rows) if (change.message) rows.delete(id);
      if (rows.size === 0) state.channels.delete(String(key[4]));
    });
  }
  const scope = JSON.stringify([userId, generation]);
  let state = entities.get(client);
  if (!state || state.scope !== scope) {
    state = { scope, channels: new Map() };
    entities.set(client, state);
  }
  let channel = state.channels.get(channelId);
  if (!channel) {
    channel = new Map();
    state.channels.set(channelId, channel);
  }
  return channel;
}

/** Re-inserted on every touch, so the first key is the least recent one. */
function keepEntity(
  rows: Map<string, MessageChange>,
  change: MessageChange,
): void {
  rows.delete(change.id);
  // A retained entity is a floor/overlay, not evidence of complete history.
  rows.set(change.id, { ...change, created: false });
  for (const id of rows.keys()) {
    if (rows.size <= ENTITY_LIMIT) break;
    rows.delete(id);
  }
}

/** Rows retained across all channels of this client's current scope. */
export function retainedEntityCount(client: QueryClient): number {
  let count = 0;
  for (const rows of entities.get(client)?.channels.values() ?? [])
    count += rows.size;
  return count;
}

function retainChange(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  incoming: MessageChange,
  cached: boolean,
): MessageChange {
  const rows = channelEntities(client, userId, generation, channelId);
  const previous = rows.get(incoming.id);
  const change = combineMessageChange(previous, incoming);
  if (cached || change.message === null) keepEntity(rows, change);
  return { ...change, created: incoming.created && change.message !== null };
}

/** Changes live only for the lifetime of a REST read, including all its pages. */
function readJournals(client: QueryClient): Map<string, ReadChanges> {
  const existing = journals.get(client);
  if (existing) return existing;
  const reads = new Map<string, ReadChanges>();
  journals.set(client, reads);
  client.getQueryCache().subscribe((event) => {
    if (event.query.queryKey[3] !== "messages") return;
    const hash = event.query.queryHash;
    if (event.type === "removed") reads.delete(hash);
    if (event.type !== "updated") return;
    if (event.action.type === "fetch")
      reads.set(hash, { changes: new Map(), manual: false });
    if (
      event.action.type === "error" ||
      (event.action.type === "success" && !event.action.manual)
    )
      reads.delete(hash);
  });
  return reads;
}

function recordChange(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  change: MessageChange,
): MessageChange {
  const query = client.getQueryCache().find({
    queryKey: messageKeys.channel(userId, generation, channelId),
    exact: true,
  });
  change = retainChange(client, userId, generation, channelId, change, !!query);
  if (!query) return change;
  const read = readJournals(client).get(query.queryHash);
  if (!read) return change;
  const previous = read.changes.get(change.id);
  const merged = combineMessageChange(previous, change);
  read.changes.set(change.id, merged);
  return merged;
}

function patchPages(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  update: (pages: MessagePage[]) => MessagePage[],
): void {
  const key = messageKeys.channel(userId, generation, channelId);
  const query = client.getQueryCache().find({ queryKey: key, exact: true });
  const previous = query?.state;
  const read = query && readJournals(client).get(query.queryHash);
  const observed = (query?.getObserversCount() ?? 0) > 0;
  if (read) read.manual = true;
  manualPatches.add(client);
  try {
    client.setQueryData<Cache>(
      key,
      (current) => {
        // An event is a delta, never proof that an unopened history is complete.
        if (!current) return undefined;
        return capLatestPage(
          { ...current, pages: update(current.pages) },
          observed,
        );
      },
      { updatedAt: previous?.dataUpdatedAt },
    );
  } finally {
    manualPatches.delete(client);
    if (read) read.manual = false;
  }
  if (previous?.isInvalidated) {
    void client.invalidateQueries({
      queryKey: key,
      exact: true,
      refetchType: "none",
    });
  }
}

/**
 * Live creates land in the newest page; keep it at one page of rows. Off
 * screen the oldest rows (and every older page, which they would otherwise
 * split from) are dropped and paged back in on scroll. On screen they move
 * one page down so the reader's history stays put: into the older page that
 * is loaded, or else into a new one (dropping them would shift everything a
 * reader scrolled up to by one row per message).
 */
function capLatestPage(data: Cache, observed: boolean): Cache {
  const [latest, next, ...rest] = data.pages;
  if (!latest || latest.messages.length <= PAGE_SIZE) return data;
  const cut = latest.messages.length - PAGE_SIZE;
  const kept = latest.messages.slice(cut);
  const head = {
    ...latest,
    messages: kept,
    has_more: true,
    older: encodeCursor(kept[0]!),
  };
  if (observed && !next)
    return {
      pages: [head, { ...latest, messages: latest.messages.slice(0, cut) }],
      pageParams: [...data.pageParams.slice(0, 1), head.older],
    };
  if (observed && next)
    return {
      ...data,
      pages: [
        head,
        {
          ...next,
          messages: [...next.messages, ...latest.messages.slice(0, cut)],
        },
        ...rest,
      ],
    };
  return { pages: [head], pageParams: data.pageParams.slice(0, 1) };
}

function mapMessages(
  pages: MessagePage[],
  update: (message: Message) => Message | null,
): MessagePage[] {
  return pages.map((page) => ({
    ...page,
    messages: page.messages
      .map((message) => update(message))
      .filter((message): message is Message => message !== null),
  }));
}

export function useMessages(channelId: string | undefined, enabled: boolean) {
  const client = useQueryClient();
  const userId = useSession((state) => state.user)?.id ?? "";
  const generation = scopeGeneration();
  return useInfiniteQuery({
    ...messageQueryOptions(client, userId, generation, channelId ?? ""),
    enabled: userId.length > 0 && Boolean(channelId) && enabled,
  });
}

/** Shared by the hook and recovery tests using the real infinite-query engine. */
export function messageQueryOptions(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
) {
  const reads = readJournals(client);
  const key = messageKeys.channel(userId, generation, channelId);
  return infiniteQueryOptions({
    queryKey: key,
    queryFn: async ({ pageParam, signal }) =>
      stampOlder(
        await remote.listMessages(
          channelId,
          { before: pageParam, limit: PAGE_SIZE },
          signal,
        ),
      ),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => olderCursor(page),
    structuralSharing: (previous, incoming) => {
      const query = client.getQueryCache().find({ queryKey: key, exact: true });
      const read = query && reads.get(query.queryHash);
      let data = incoming as Cache;
      if (!manualPatches.has(client)) {
        const floors = channelEntities(client, userId, generation, channelId);
        for (const page of data.pages)
          for (const message of page.messages)
            keepEntity(
              floors,
              combineMessageChange(floors.get(message.id), {
                id: message.id,
                message,
                created: false,
              }),
            );
        data = {
          ...data,
          pages: applyMessageChanges(data.pages, floors.values()),
        };
      }
      const merged =
        read && !read.manual && read.changes.size > 0
          ? {
              ...data,
              pages: applyMessageChanges(data.pages, read.changes.values()),
            }
          : data;
      return replaceEqualDeep(previous, merged);
    },
    staleTime: STALE_MS,
    retry: false,
    refetchOnWindowFocus: false,
  });
}

export type SendInput = {
  content: string;
  /** Up to ATTACHMENTS_MAX files, uploaded in this order. */
  files?: File[];
  /** Sent without files. */
  gif?: GifPick;
  /** Answer this message of the channel. */
  replyTo?: ReplyTarget;
};

function localAttachment(file: File): Attachment {
  const contentType = inferContentType(file);
  return {
    id: `tmp:${randomUuid()}`,
    filename: fileNameOf(file).replace(/^.*[/\\]/, ""),
    content_type: contentType,
    size: file.size,
    preview_url: isImageType(contentType)
      ? URL.createObjectURL(file)
      : undefined,
    description: isImageType(contentType) ? altTextOf(file) : undefined,
  };
}

/** Whether the try still owns its attempt: the account is the same, and
 *  nobody stopped it (`stopUpload`). */
function holds(attempt: SendAttempt): boolean {
  return stampHolds(attempt.stamp) && !attempt.controller.signal.aborted;
}

function requireAttempt(attempt: SendAttempt): void {
  if (!holds(attempt)) throw new DOMException("Session changed", "AbortError");
}

/** The attempt owns its file/status even when the mutation observer
 *  unmounts. Settles once the message is sent, also when it waited in the
 *  queue for the connection first (GEL-306), and fails once it ends
 *  failed or cancelled. */
export async function sendMessageAttempt(
  channelId: string,
  author: MessageAuthor,
  input: SendInput & { attemptId?: string },
): Promise<Message> {
  let attempt = input.attemptId
    ? usePendingMessages.getState().attempts[input.attemptId]
    : undefined;
  if (
    input.attemptId &&
    (!attempt || attempt.status === "sending" || attempt.status === "queued")
  )
    throw new Error(translate(chat, "send.running"));
  if (!attempt) {
    const stamp = takeStamp();
    if (!stamp || stamp.userId !== author.id)
      throw new DOMException("Session changed", "AbortError");
    const id = tmpId();
    attempt = {
      id,
      channelId,
      stamp,
      content: normaliseContent(input.content),
      files: input.gif ? [] : (input.files ?? []),
      uploadedIds: [],
      uploadBreaks: 0,
      gif: input.gif,
      reply: input.replyTo?.original,
      replyMention: input.replyTo?.notify ?? true,
      createdAt: Date.now(),
      status: "sending",
      stage: input.files?.length && !input.gif ? "presign" : "bind",
      retry: true,
      controller: new AbortController(),
    };
    addPending(channelId, {
      id,
      channel_id: channelId,
      author,
      content: attempt.content,
      created_at: new Date(attempt.createdAt).toISOString(),
      edited_at: null,
      attachments: attempt.files.map((file) => ({
        ...localAttachment(file),
        upload: "waiting" as const,
      })),
      gif: input.gif?.gif ?? null,
      reply: attempt.reply ?? null,
      // Unsent: nobody has reacted yet, and the server resolves mentions.
      reactions: [],
      mentions: [],
      mention_everyone: false,
    });
  } else {
    // "Erneut senden" starts over.
    attempt = { ...attempt, uploadBreaks: 0 };
  }
  requireAttempt(attempt);
  if (attempt.channelId !== channelId)
    throw new Error(translate(chat, "send.wrongChannel"));
  // Offline, or behind sends of this channel still waiting: it waits too,
  // so nothing overtakes them.
  const online = onlineManager.isOnline();
  if (!online || queueAhead(attempt)) {
    saveAttempt({ ...attempt, status: "queued", error: undefined });
    if (online) flushOutbox();
    else flushLater();
    return awaitAttempt(attempt.id);
  }
  try {
    return await deliver(attempt);
  } catch (error) {
    if (!holds(attempt) || statusOf(attempt.id) !== "queued") throw error;
    flushLater();
    return awaitAttempt(attempt.id);
  }
}

/** One try of an attempt: it ends sent, or saved as queued or failed with
 *  the error thrown. */
async function deliver(attempt: SendAttempt): Promise<Message> {
  const channelId = attempt.channelId;
  attempt = { ...attempt, status: "sending", error: undefined };
  saveAttempt(attempt);
  try {
    requireAttempt(attempt);
    // One after another: the upload link is the bottleneck, and a retry
    // continues after the files that already arrived.
    for (
      let index = attempt.uploadedIds.length;
      index < attempt.files.length;
      index++
    ) {
      const file = attempt.files[index]!;
      const filename = fileNameOf(file);
      const known = arrived.get(file);
      if (
        known &&
        known.userId === attempt.stamp.userId &&
        known.channelId === channelId &&
        known.name === filename
      ) {
        attempt = {
          ...attempt,
          uploadedIds: [...attempt.uploadedIds, known.id],
        };
        saveAttempt(attempt);
        markUpload(channelId, attempt.id, index, "done");
        continue;
      }
      attempt = { ...attempt, stage: "presign" };
      saveAttempt(attempt);
      markUpload(channelId, attempt.id, index, "uploading");
      const presign = await remote.presignAttachment(channelId, {
        filename,
        content_type: inferContentType(file),
        size: file.size,
      });
      requireAttempt(attempt);
      attempt = { ...attempt, stage: "upload" };
      saveAttempt(attempt);
      // Whole percents only: every step re-renders the row.
      let shown = -1;
      const uploading = attempt.id;
      await remote.putPresigned(
        presign.upload_url,
        file,
        presign.headers,
        attempt.controller.signal,
        (share) => {
          const percent = Math.floor(share * 100);
          if (percent === shown) return;
          shown = percent;
          markUpload(channelId, uploading, index, "uploading", percent / 100);
        },
      );
      requireAttempt(attempt);
      arrived.set(file, {
        userId: attempt.stamp.userId,
        channelId,
        id: presign.id,
        name: filename,
      });
      attempt = {
        ...attempt,
        uploadedIds: [...attempt.uploadedIds, presign.id],
      };
      saveAttempt(attempt);
      markUpload(channelId, attempt.id, index, "done");
    }
    requireAttempt(attempt);
    attempt = { ...attempt, stage: "bind" };
    saveAttempt(attempt);
    const descriptions: Record<string, string> = {};
    const uploadedIds = attempt.uploadedIds;
    attempt.files.forEach((file, index) => {
      const text = altTextOf(file);
      const id = uploadedIds[index];
      if (text && id && isImageType(inferContentType(file)))
        descriptions[id] = text;
    });
    // A repeat carries the same nonce: a v0.18 server answers it with the
    // message it saved the first time.
    const message = await remote.createMessage(
      channelId,
      attempt.content,
      attempt.uploadedIds,
      attempt.gif,
      attempt.reply
        ? { id: attempt.reply.id, mention: attempt.replyMention }
        : undefined,
      attemptNonce(attempt.id),
      descriptions,
    );
    requireAttempt(attempt);
    // Bound now; attaching the same file again needs a new upload.
    for (const file of attempt.files) arrived.delete(file);
    // A no-op when the live event took over the row already (#355).
    confirmPending(channelId, attempt.id, message);
    takeEcho(attempt.id);
    forgetAttempt(attempt.id);
    return message;
  } catch (error) {
    // Stopped, or the account left: the attempt is not this try's any more.
    if (!holds(attempt)) throw error;
    // The live event showed it saved: only the answer did not come back.
    const echo = takeEcho(attempt.id);
    if (echo) {
      for (const file of attempt.files) arrived.delete(file);
      forgetAttempt(attempt.id);
      return echo;
    }
    if (blockedPeer(error)) {
      // The user blocked the peer elsewhere meanwhile (#619): no failed
      // row; the DM reloads to its "blocked" bar (`useSendMessage`).
      removePending(channelId, attempt.id);
      forgetAttempt(attempt.id);
      throw error;
    }
    // An upload that breaks off while the gateway is connected does not
    // break for want of a connection: it gets a few more tries, not all.
    const broke =
      sendOutcome(error) === "queued" &&
      attempt.stage === "upload" &&
      watched?.status === "open";
    const uploadBreaks = attempt.uploadBreaks + (broke ? 1 : 0);
    const status =
      broke && uploadBreaks > UPLOAD_RETRIES ? "failed" : sendOutcome(error);
    const rejected = rejectedUploads(error, attempt.files);
    if (rejected)
      for (const file of rejectedFiles(error, attempt.files))
        arrived.delete(file);
    const failure =
      status === "queued"
        ? // The row says it waits for the connection.
          { text: undefined, retry: false }
        : rejected
          ? // A rejection naming its files says why itself.
            {
              text: sendFailure(null, attempt.stage, false).text,
              retry: uploadRetryHelps(error),
            }
          : sendFailure(error, attempt.stage, attempt.gif !== undefined);
    saveAttempt({
      ...attempt,
      // Uploads the server turned down (expired, gone, wrong size or
      // content) go up again on a retry; the others bind as they are.
      uploadedIds: rejected ? [] : attempt.uploadedIds,
      uploadBreaks,
      status,
      error:
        failure.text === undefined
          ? undefined
          : [failure.text, ...(rejected ?? [])].join(" "),
      retry: failure.retry,
    });
    // The file it broke on is not going up now.
    markUpload(channelId, attempt.id, attempt.uploadedIds.length, "waiting");
    // No toast: the row itself says it was not sent and offers the retry.
    throw error;
  }
}

function statusOf(id: string): SendAttempt["status"] | undefined {
  return usePendingMessages.getState().attempts[id]?.status;
}

/** Waits between tries while sends wait for the connection: also where
 *  only the socket is blocked, or the device says offline wrongly (captive
 *  portals, some VPN or WebKitGTK setups). */
export const FLUSH_RETRY_MS = { first: 2_000, max: 60_000 } as const;

/** The queue's runner. Each account generation gets its own, so a run or
 *  a timer of the previous account never sends for, or blocks, the next. */
type Runner = {
  generation: number;
  running: boolean;
  /** A trigger came during the run: once it ends, it runs again. */
  again: boolean;
  /** The attempt the run is sending. */
  current: string | null;
  delay: number;
  timer: ReturnType<typeof setTimeout> | undefined;
};
let runner: Runner | null = null;

function currentRunner(): Runner {
  const generation = scopeGeneration();
  if (runner?.generation !== generation) {
    clearTimeout(runner?.timer);
    runner = {
      generation,
      running: false,
      again: false,
      current: null,
      delay: FLUSH_RETRY_MS.first,
      timer: undefined,
    };
  }
  return runner;
}

/** The oldest queued send of the account, if any. */
function nextQueued(): SendAttempt | undefined {
  let next: SendAttempt | undefined;
  for (const attempt of Object.values(usePendingMessages.getState().attempts))
    if (
      attempt.status === "queued" &&
      stampHolds(attempt.stamp) &&
      (!next || attempt.createdAt < next.createdAt)
    )
      next = attempt;
  return next;
}

/** Whether an earlier send of the channel waits for, or is being sent by,
 *  the queue. */
function queueAhead(attempt: SendAttempt): boolean {
  const attempts = usePendingMessages.getState().attempts;
  const flushing = attempts[currentRunner().current ?? ""];
  if (flushing?.channelId === attempt.channelId) return true;
  return Object.values(attempts).some(
    (other) =>
      other.id !== attempt.id &&
      other.channelId === attempt.channelId &&
      other.status === "queued" &&
      other.createdAt <= attempt.createdAt,
  );
}

/**
 * Sends the queued messages now, one at a time, oldest first. One the
 * connection keeps from going stops the run, and the next try comes after
 * a wait that doubles up to a minute; one the server refuses stays failed
 * and the run goes on.
 */
export function flushOutbox(): void {
  const run = currentRunner();
  clearTimeout(run.timer);
  run.timer = undefined;
  if (run.running) {
    run.again = true;
    return;
  }
  run.running = true;
  void drain(run).finally(() => {
    run.running = false;
    run.current = null;
    if (scopeGeneration() === run.generation && nextQueued()) flushLater();
  });
}

/** The next try, after the current wait, unless one is due already. */
function flushLater(): void {
  const run = currentRunner();
  if (run.running || run.timer !== undefined) return;
  const delay = run.delay;
  run.delay = Math.min(delay * 2, FLUSH_RETRY_MS.max);
  run.timer = setTimeout(() => {
    run.timer = undefined;
    if (scopeGeneration() === run.generation) flushOutbox();
  }, delay);
}

async function drain(run: Runner): Promise<void> {
  const live = () => scopeGeneration() === run.generation;
  do {
    run.again = false;
    for (let next = nextQueued(); next && live(); next = nextQueued()) {
      run.current = next.id;
      try {
        settleAttempt(next.id, { message: await deliver(next) });
        run.delay = FLUSH_RETRY_MS.first;
      } catch (error) {
        if (statusOf(next.id) === "queued") break;
        settleAttempt(next.id, { error });
      }
    }
    run.current = null;
  } while (run.again && live());
  if (!nextQueued()) run.delay = FLUSH_RETRY_MS.first;
}

/** How often an upload that breaks off while connected goes again by itself
 *  (GEL-307). */
const UPLOAD_RETRIES = 2;

type WatchedGateway = Pick<Gateway, "onStatus" | "status">;
/** The gateway `watchOutbox` follows: without one, nothing is connected. */
let watched: WatchedGateway | null = null;

/** What starts a run of the queue: the gateway connecting, and the device
 *  going online. Returns the unsubscribe. */
export function watchOutbox(gateway: WatchedGateway): () => void {
  watched = gateway;
  const offStatus = gateway.onStatus((status) => {
    if (status === "open") flushOutbox();
  });
  const offOnline = onlineManager.subscribe((online) => {
    if (online) flushOutbox();
  });
  // Sends that came back with the account go now.
  flushOutbox();
  return () => {
    if (watched === gateway) watched = null;
    offStatus();
    offOnline();
  };
}

/** Mounted once per signed-in account (AppShell). */
export function useOutbox(userId: string | null): void {
  useEffect(() => (userId ? watchOutbox(getGateway()) : undefined), [userId]);
}

/** Uploads that arrived, by file. A retry, or a draft taken back from a
 *  failed send, binds them again instead of uploading (and reserving
 *  quota for) the same file twice; an upload waits an hour for its
 *  message on the server, under the name it went up with. One the bind
 *  turns down is forgotten. */
const arrived = new WeakMap<
  File,
  { userId: string; channelId: string; id: string; name: string }
>();

/** The files a rejection is about: those the server pointed at, or all of
 *  them when it could not say which (expired, gone, wrong size). */
function rejectedFiles(error: unknown, files: readonly File[]): File[] {
  if (!(error instanceof ApiError)) return [];
  const named = Object.keys(error.fields).flatMap((field) => {
    const at = /^attachment_ids\.(\d+)$/.exec(field);
    const file = at ? files[Number(at[1])] : undefined;
    return file ? [file] : [];
  });
  const blanket = Object.entries(error.fields).some(
    ([field, code]) =>
      (field === "attachment_ids" && code === "invalid") ||
      (field === "size" && code === "invalid"),
  );
  return blanket ? [...files] : named;
}

/** The bind's complaints about uploaded files, naming each file the
 *  server pointed at (`attachment_ids.<n>`); null when it had none. */
export function rejectedUploads(
  error: unknown,
  files: readonly File[],
): string[] | null {
  if (!(error instanceof ApiError) || error.code !== "validation_failed")
    return null;
  const fields = Object.entries(error.fields);
  if (
    !fields.some(
      ([field, code]) =>
        field.startsWith("attachment_ids.") ||
        (field === "attachment_ids" && code === "invalid") ||
        // The bind's: an upload of another size than announced. The
        // presign's `size` (empty, too large) is about the file itself.
        (field === "size" && code === "invalid"),
    )
  )
    return null;
  return fields.flatMap(([field, code]) => {
    const at = /^attachment_ids\.(\d+)$/.exec(field);
    const file = at ? files[Number(at[1])] : undefined;
    return file && code
      ? [`${fileNameOf(file)}: ${fieldMessage(field, code)}`]
      : [];
  });
}

/** The send was refused because the user blocks the peer (#565). */
function blockedPeer(error: unknown): boolean {
  return error instanceof ApiError && error.code === "blocked";
}

export function useSendMessage(channelId: string, author: MessageAuthor) {
  const client = useQueryClient();
  return useMutation(sendMessageOptions(client, channelId, author));
}

export function sendMessageOptions(
  client: QueryClient,
  channelId: string,
  author: MessageAuthor,
) {
  return {
    onMutate: () => takeStamp(),
    // Only a send the server took counts against a message request.
    onSuccess: (
      message: Message,
      _input: SendInput & { attemptId?: string },
      stamp: ScopeStamp | undefined,
    ) => {
      if (!stampHolds(stamp)) return;
      countRequestSend(client, stamp, channelId);
      notifyDroppedMentions(message);
    },
    onSettled: (
      _result: Message | undefined,
      error: Error | null,
      _input: SendInput & { attemptId?: string },
      stamp: ScopeStamp | undefined,
    ) => {
      if (!stampHolds(stamp)) return;
      void refreshChatWorkflows(client, stamp, channelId);
      if (blockedPeer(error)) void refreshBlocks(client, stamp.userId);
    },
    mutationFn: (input: SendInput & { attemptId?: string }) =>
      sendMessageAttempt(channelId, author, input),
    retry: false,
    // Paused offline, the attempt would not even show its row; it waits
    // in the queue instead.
    networkMode: "always" as const,
  };
}

// A per-row token also covers a delete whose optimistic row is absent.
const rowVersions = new WeakMap<
  QueryClient,
  { scope: string; versions: Map<string, number> }
>();
function rowVersion(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  id: string,
  bump = false,
): number {
  const scope = JSON.stringify([userId, generation]);
  let state = rowVersions.get(client);
  if (!state || state.scope !== scope) {
    state = { scope, versions: new Map() };
    rowVersions.set(client, state);
  }
  const versions = state.versions;
  const key = JSON.stringify([channelId, id]);
  const version = (versions.get(key) ?? 0) + (bump ? 1 : 0);
  if (bump) versions.set(key, version);
  return version;
}
/** A live change only needs to outdate the token of an in-flight mutation. */
function bumpRowVersion(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  id: string,
): void {
  const state = rowVersions.get(client);
  if (state?.scope !== JSON.stringify([userId, generation])) return;
  const key = JSON.stringify([channelId, id]);
  const version = state.versions.get(key);
  if (version !== undefined) state.versions.set(key, version + 1);
}

export function editMessageOptions(client: QueryClient, channelId: string) {
  return {
    mutationFn: ({ id, content }: { id: string; content: string }) =>
      remote.updateMessage(id, normaliseContent(content)),
    onMutate: ({ id, content }: { id: string; content: string }) => {
      const stamp = takeStamp();
      if (!stamp) throw new DOMException("Session changed", "AbortError");
      const cache = client.getQueryData<Cache>(
        messageKeys.channel(stamp.userId, stamp.generation, channelId),
      );
      const previous = cache?.pages
        .flatMap((page) => page.messages)
        .find((row) => row.id === id);
      const optimistic = previous && {
        ...previous,
        content: normaliseContent(content),
        edited_at: now(),
      };
      const version = rowVersion(
        client,
        stamp.userId,
        stamp.generation,
        channelId,
        id,
        true,
      );
      if (optimistic)
        patchPages(client, stamp.userId, stamp.generation, channelId, (pages) =>
          mapMessages(pages, (row) => (row.id === id ? optimistic : row)),
        );
      return { ...stamp, id, previous, optimistic, version };
    },
    onError: (
      error: Error,
      _vars: { id: string; content: string },
      ctx: EditContext | undefined,
    ) => {
      if (!stampHolds(ctx)) return;
      if (
        rowVersion(client, ctx.userId, ctx.generation, channelId, ctx.id) ===
          ctx.version &&
        ctx.previous
      )
        patchPages(client, ctx.userId, ctx.generation, channelId, (pages) =>
          mapMessages(pages, (row) =>
            row.id === ctx.id &&
            row.content === ctx.optimistic?.content &&
            row.edited_at === ctx.optimistic.edited_at
              ? ctx.previous!
              : row,
          ),
        );
      void client.invalidateQueries({
        queryKey: messageKeys.channel(ctx.userId, ctx.generation, channelId),
        exact: true,
      });
      notifyError(error, translate(chat, "row.editFailed"));
    },
    onSuccess: (
      message: Message,
      _vars: { id: string; content: string },
      ctx: EditContext | undefined,
    ) => {
      if (!stampHolds(ctx)) return;
      notifyDroppedMentions(message);
      const versionMatches =
        rowVersion(client, ctx.userId, ctx.generation, channelId, ctx.id) ===
        ctx.version;
      const current = client
        .getQueryData<Cache>(
          messageKeys.channel(ctx.userId, ctx.generation, channelId),
        )
        ?.pages.flatMap((page) => page.messages)
        .find((row) => row.id === ctx.id);
      const ownsOptimistic =
        versionMatches &&
        current !== undefined &&
        current.content === ctx.optimistic?.content &&
        current.edited_at === ctx.optimistic.edited_at;
      // The answer carries its revision (the server always sends one), which
      // orders it against a newer edit or event that arrived meanwhile.
      const change = recordChange(
        client,
        ctx.userId,
        ctx.generation,
        channelId,
        { id: message.id, message, created: false },
      );
      patchPages(client, ctx.userId, ctx.generation, channelId, (pages) =>
        ownsOptimistic
          ? mapMessages(pages, (row) =>
              row.id === ctx.id ? change.message : row,
            )
          : applyMessageChanges(pages, [change]),
      );
    },
  };
}
type EditContext = import("../auth/scope.ts").ScopeStamp & {
  id: string;
  previous?: Message;
  optimistic?: Message;
  version: number;
};

/** Sets or clears the alt text of one of my pictures (#575): an edit of
 *  the message that leaves its text alone. */
export function useEditAltText(channelId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({
      messageId,
      attachmentId,
      text,
    }: {
      messageId: string;
      attachmentId: string;
      text: string;
      scope: import("../auth/scope.ts").ScopeStamp;
    }) => remote.updateAltText(messageId, attachmentId, text),
    onSuccess: (message: Message, { scope }) => {
      if (stampHolds(scope))
        applyMessageEdited(
          client,
          scope.userId,
          scope.generation,
          channelId,
          message,
        );
    },
  });
}

export function useEditMessage(channelId: string) {
  const client = useQueryClient();
  return useMutation({
    ...editMessageOptions(client, channelId),
    onSettled: (_result, _error, _input, stamp) => {
      if (stampHolds(stamp))
        void refreshChatWorkflows(client, stamp, channelId);
    },
  });
}

/** WS create: append if the row is not already in a page. */
export function applyMessageCreated(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  bumpRowVersion(client, userId, generation, channelId, message.id);
  const change = recordChange(client, userId, generation, channelId, {
    id: message.id,
    message,
    created: true,
  });
  patchPages(client, userId, generation, channelId, (pages) =>
    applyMessageChanges(pages, [change]),
  );
}

/** Search hits and the jump-to context show reply previews too. */
function refreshSideReplies(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  id: string,
  original: Message | null,
): void {
  const prefix = ["user", userId, generation];
  for (const kind of ["message-search", "message-context"])
    client.setQueriesData<InfiniteData<{ messages: Message[] }>>(
      { queryKey: [...prefix, kind, channelId] },
      (data) =>
        data && { ...data, pages: refreshReplies(data.pages, id, original) },
    );
}

/** WS edit: replace the row in place. */
export function applyMessageEdited(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  bumpRowVersion(client, userId, generation, channelId, message.id);
  const change = recordChange(client, userId, generation, channelId, {
    id: message.id,
    message,
    created: false,
  });
  patchPages(client, userId, generation, channelId, (pages) =>
    refreshReplies(applyMessageChanges(pages, [change]), message.id, message),
  );
  refreshSideReplies(
    client,
    userId,
    generation,
    channelId,
    message.id,
    message,
  );
  refreshReplyTarget(userId, channelId, message.id, message);
}

/** WS / optimistic delete: drop the row, keep page cursors. */
export function applyMessageDeleted(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  messageId: string,
  revision?: number,
): void {
  bumpRowVersion(client, userId, generation, channelId, messageId);
  const change = recordChange(client, userId, generation, channelId, {
    id: messageId,
    message: null,
    created: false,
    revision,
  });
  patchPages(client, userId, generation, channelId, (pages) =>
    refreshReplies(applyMessageChanges(pages, [change]), messageId, null),
  );
  refreshSideReplies(client, userId, generation, channelId, messageId, null);
  refreshReplyTarget(userId, channelId, messageId, null);
}

/**
 * A member's account was deleted (#519): their messages leave every cached
 * history of these channels, as if each had been deleted on its own, so
 * replies to them read as deleted. Only histories already loaded change.
 */
export function dropAuthorMessages(
  client: QueryClient,
  userId: string,
  generation: number,
  channelIds: readonly string[],
  authorId: string,
): void {
  for (const channelId of channelIds) {
    const cached = client.getQueryData<Cache>(
      messageKeys.channel(userId, generation, channelId),
    );
    if (!cached) continue;
    const ids = cached.pages.flatMap((page) =>
      page.messages
        .filter((message) => message.author.id === authorId)
        .map((message) => message.id),
    );
    for (const id of ids)
      applyMessageDeleted(client, userId, generation, channelId, id);
  }
}

/**
 * Someone changed their name or picture (GEL-278): their messages and the
 * replies to them, in every cached history, show it.
 */
export function applyAuthorProfile(
  client: QueryClient,
  userId: string,
  generation: number,
  profile: Pick<ProfileChange, "user_id" | "name" | "avatar_url">,
): void {
  const wrote = (message: Message) => message.author.id === profile.user_id;
  const answered = (message: Message) =>
    message.reply?.author?.id === profile.user_id;
  const stale = (message: Message) => wrote(message) || answered(message);
  const patched = (message: Message): Message => ({
    ...message,
    author: wrote(message)
      ? {
          ...message.author,
          name: profile.name,
          avatar_url: profile.avatar_url,
        }
      : message.author,
    reply:
      message.reply?.author && answered(message)
        ? {
            ...message.reply,
            author: { ...message.reply.author, name: profile.name },
          }
        : message.reply,
  });
  for (const query of client.getQueryCache().findAll({
    queryKey: ["user", userId, generation, "messages"],
  })) {
    const channelId = query.queryKey[4];
    const cached = query.state.data as Cache | undefined;
    if (
      typeof channelId !== "string" ||
      !cached?.pages.some((page) => page.messages.some(stale))
    )
      continue;
    patchPages(client, userId, generation, channelId, (pages) =>
      pages.map((page) =>
        page.messages.some(stale)
          ? {
              ...page,
              messages: page.messages.map((message) =>
                stale(message) ? patched(message) : message,
              ),
            }
          : page,
      ),
    );
  }
}

export function applyChannelEvent(
  client: QueryClient,
  userId: string,
  generation: number,
  event: {
    t: "c" | "e" | "d";
    c?: string;
    i?: string;
    d?: unknown;
    r?: number;
  },
): void {
  const channelId = event.c;
  if (!channelId || userId.length === 0) return;
  if (event.t === "d" && event.i) {
    applyMessageDeleted(
      client,
      userId,
      generation,
      channelId,
      event.i,
      event.r,
    );
    return;
  }
  if (event.t !== "c" && event.t !== "e") return;
  // A channel's creates and edits carry the whole message.
  if (!isMessage(event.d)) {
    reportMalformed("message event", event.d);
    return;
  }
  const message = {
    ...event.d,
    ...(event.r !== undefined ? { revision: event.r } : {}),
    ...(event.d.reply === undefined ? {} : { reply: asReply(event.d.reply) }),
    ...(event.d.previews === undefined
      ? {}
      : { previews: asPreviewList(event.d.previews) }),
  };
  if (event.t === "c") {
    applyMessageCreated(client, userId, generation, channelId, message);
    confirmEcho(channelId, userId, message);
  } else applyMessageEdited(client, userId, generation, channelId, message);
}

type DeleteContext = import("../auth/scope.ts").ScopeStamp & {
  id: string;
  previous?: Message;
  page: number;
  version: number;
};
export function deleteMessageOptions(client: QueryClient, channelId: string) {
  return {
    mutationFn: (id: string) => remote.deleteMessage(id),
    onSuccess: (_result: null, id: string, ctx: DeleteContext | undefined) => {
      if (stampHolds(ctx))
        applyMessageDeleted(client, ctx.userId, ctx.generation, channelId, id);
    },
    onMutate: (id: string) => {
      const stamp = takeStamp();
      if (!stamp) throw new DOMException("Session changed", "AbortError");
      const cache = client.getQueryData<Cache>(
        messageKeys.channel(stamp.userId, stamp.generation, channelId),
      );
      const page =
        cache?.pages.findIndex((page) =>
          page.messages.some((row) => row.id === id),
        ) ?? -1;
      const previous = cache?.pages[page]?.messages.find(
        (row) => row.id === id,
      );
      const version = rowVersion(
        client,
        stamp.userId,
        stamp.generation,
        channelId,
        id,
        true,
      );
      patchPages(client, stamp.userId, stamp.generation, channelId, (pages) =>
        mapMessages(pages, (row) => (row.id === id ? null : row)),
      );
      return { ...stamp, id, previous, page, version };
    },
    onError: (error: Error, _id: string, ctx: DeleteContext | undefined) => {
      if (!stampHolds(ctx)) return;
      if (
        ctx.previous &&
        rowVersion(client, ctx.userId, ctx.generation, channelId, ctx.id) ===
          ctx.version
      )
        patchPages(client, ctx.userId, ctx.generation, channelId, (pages) => {
          if (
            pages.some((page) => page.messages.some((row) => row.id === ctx.id))
          )
            return pages;
          return pages.map((page, index) =>
            index === Math.min(ctx.page, pages.length - 1)
              ? {
                  ...page,
                  messages: [...page.messages, ctx.previous!].sort(
                    (a, b) =>
                      a.created_at.localeCompare(b.created_at) ||
                      a.id.localeCompare(b.id),
                  ),
                }
              : page,
          );
        });
      void client.invalidateQueries({
        queryKey: messageKeys.channel(ctx.userId, ctx.generation, channelId),
        exact: true,
      });
      notifyError(error, translate(chat, "delete.failed"));
    },
  };
}
export function useDeleteMessage(channelId: string) {
  const client = useQueryClient();
  return useMutation({
    ...deleteMessageOptions(client, channelId),
    onSettled: (_result, _error, _input, stamp) => {
      if (stampHolds(stamp))
        void refreshChatWorkflows(client, stamp, channelId);
    },
  });
}

export { isPendingId };
