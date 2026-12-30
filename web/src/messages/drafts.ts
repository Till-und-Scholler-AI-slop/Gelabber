// Unsent messages per account and conversation. The text and what it answers
// survive a restart of the app for a week (GEL-342); attached files and GIFs
// only live in this tab, and so does a reply without a text.
import { useCallback, useSyncExternalStore } from "react";
import { inferContentType, isImageType } from "./rules.ts";
import { waitingAccounts } from "../auth/accountsHere.ts";
import { scopeGeneration, stampHolds } from "../auth/scope.ts";
import type { GifPick } from "../gifs/api.ts";
import { asReply, type AnsweredMessage } from "./types.ts";

/** What the draft answers, and whether the answer mentions the original's
 *  author like an @mention (GEL-228). */
export type ReplyTarget = {
  original: AnsweredMessage;
  notify: boolean;
  /** Comes from the storage, and the server has not said since whether the
   *  original is still there: only its author is known. */
  unchecked?: true;
};

export type Draft = {
  text: string;
  files: File[];
  /** Goes out with the text (GEL-351), never together with `files`. */
  gif?: GifPick | undefined;
  reply?: ReplyTarget | undefined;
};
const memory = new Map<string, Draft>();
/** Object URLs of a draft's pictures, by file. */
const previews = new Map<string, Map<File, string>>();
const none: ReadonlyMap<File, string> = new Map();
const prefix = "gelabber:chat-draft:";
/** A stored text older than this is dropped instead of restored. */
export const DRAFT_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
let account: string | null = null;
const listeners = new Set<() => void>();
const accountPrefix = (userId: string) =>
  `${prefix}${encodeURIComponent(userId)}:`;
const key = (userId: string, channelId: string) =>
  `${accountPrefix(userId)}${encodeURIComponent(channelId)}`;

function storage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}

function changed(): void {
  for (const listener of listeners) listener();
}

type StoredDraft = { text: string; reply?: ReplyTarget | undefined };

/** The stored part of a reply target, or none when it is not whole: the
 *  draft is a normal message then. */
function storedReply(value: unknown): ReplyTarget | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const { id, author, notify } = value as Record<string, unknown>;
  const original = asReply({ id, author });
  if (!original?.author || typeof notify !== "boolean") return undefined;
  return {
    original: { ...original, author: original.author },
    notify,
    unchecked: true,
  };
}

/** The stored draft, or none when it expired or is unreadable. */
function storedDraft(value: string | null, now: number): StoredDraft | null {
  if (!value) return null;
  try {
    const parsed: unknown = JSON.parse(value);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      "text" in parsed &&
      "at" in parsed &&
      typeof parsed.text === "string" &&
      typeof parsed.at === "number" &&
      parsed.text &&
      now - parsed.at < DRAFT_MAX_AGE_MS
    )
      return {
        text: parsed.text,
        reply: storedReply("reply" in parsed ? parsed.reply : undefined),
      };
  } catch {
    /* Not ours, or damaged: no draft. */
  }
  return null;
}

/** What the storage keeps of a draft, besides its time. */
function storable({ text, reply }: Draft) {
  if (!reply) return { text };
  const { id, author } = reply.original;
  return { text, reply: { id, author, notify: reply.notify } };
}

/** Whether `value` already keeps `draft`: the week counts from the last
 *  change, and hearing that the original is still there is none. */
function holds(value: string | null, draft: Draft): boolean {
  if (!value) return false;
  try {
    const { at } = JSON.parse(value) as { at?: unknown };
    return value === JSON.stringify({ ...storable(draft), at });
  } catch {
    return false;
  }
}

export function loadDraft(userId: string, channelId: string): Draft {
  const id = key(userId, channelId);
  const cached = memory.get(id);
  if (cached) return cached;
  let stored: StoredDraft | null = null;
  try {
    const value = storage()?.getItem(id) ?? null;
    stored = storedDraft(value, Date.now());
    if (value !== null && !stored) storage()?.removeItem(id);
  } catch {
    /* Storage quota/privacy. */
  }
  const draft: Draft = { text: "", files: [], ...stored };
  memory.set(id, draft);
  return draft;
}

const unsent = (draft: Draft) =>
  draft.text.trim().length > 0 ||
  draft.files.length > 0 ||
  draft.gif !== undefined;

/** Whether the conversation has an unsent text, file or GIF. */
export function hasDraft(userId: string, channelId: string): boolean {
  return Boolean(userId) && unsent(loadDraft(userId, channelId));
}

/** Whether any conversation of the account has an unsent text, file or GIF,
 * also one written in another tab: signing out drops them all. */
export function hasDrafts(userId: string): boolean {
  const own = accountPrefix(userId);
  for (const [id, draft] of memory)
    if (id.startsWith(own) && unsent(draft)) return true;
  const target = storage();
  const now = Date.now();
  try {
    return Object.keys(target ?? {}).some(
      (id) =>
        id.startsWith(own) &&
        Boolean(storedDraft(target?.getItem(id) ?? null, now)?.text.trim()),
    );
  } catch {
    return false;
  }
}

export function subscribeDrafts(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** `hasDraft`, kept current while the user types elsewhere. */
export function useHasDraft(userId: string, channelId: string): boolean {
  return useSyncExternalStore(
    subscribeDrafts,
    () => hasDraft(userId, channelId),
    () => false,
  );
}

export function saveDraft(
  userId: string,
  channelId: string,
  draft: Draft,
): void {
  const id = key(userId, channelId);
  const previous = previews.get(id) ?? new Map<File, string>();
  const next = new Map<File, string>();
  for (const file of draft.files) {
    const url = previous.get(file);
    if (url) next.set(file, url);
    else if (isImageType(inferContentType(file)))
      next.set(file, URL.createObjectURL(file));
  }
  for (const [file, url] of previous)
    if (!next.has(file)) URL.revokeObjectURL(url);
  if (next.size > 0) previews.set(id, next);
  else previews.delete(id);
  if (!draft.text && draft.files.length === 0 && !draft.reply && !draft.gif)
    memory.delete(id);
  else memory.set(id, draft);
  try {
    const target = storage();
    if (!draft.text) target?.removeItem(id);
    else if (!holds(target?.getItem(id) ?? null, draft))
      target?.setItem(
        id,
        JSON.stringify({ ...storable(draft), at: Date.now() }),
      );
  } catch {
    /* The in-memory draft remains available. */
  }
  changed();
}

/** Initial session bootstrap preserves stored drafts; logout/account change
 * releases them, but for the accounts still signed in here (GEL-281).
 * Expired ones go at the same time. */
export function bindDraftAccount(next: string | null): void {
  const target = storage();
  const retain = next === account ? next : account === null ? next : null;
  const kept = [...waitingAccounts(), ...(retain ? [retain] : [])].map(
    accountPrefix,
  );
  const keeps = (id: string) => kept.some((p) => id.startsWith(p));
  for (const id of memory.keys()) if (!keeps(id)) memory.delete(id);
  for (const [id, urls] of previews) {
    if (!keeps(id)) {
      for (const url of urls.values()) URL.revokeObjectURL(url);
      previews.delete(id);
    }
  }
  const now = Date.now();
  try {
    for (const id of Object.keys(target ?? {})) {
      if (!id.startsWith(prefix)) continue;
      if (!keeps(id) || !storedDraft(target?.getItem(id) ?? null, now))
        target?.removeItem(id);
    }
  } catch {
    /* Storage may be disabled. */
  }
  account = next;
  changed();
}

export function useChatDraft(userId: string, channelId: string) {
  const generation = scopeGeneration();
  // Also what changes it from elsewhere: a message scheduled from it.
  const load = () => loadDraft(userId, channelId);
  const draft = useSyncExternalStore(subscribeDrafts, load, load);
  const update = useCallback(
    (patch: Partial<Draft>) => {
      if (!stampHolds({ userId, generation })) return;
      saveDraft(userId, channelId, {
        ...loadDraft(userId, channelId),
        ...patch,
      });
    },
    [userId, generation, channelId],
  );
  return [draft, update, previews.get(key(userId, channelId)) ?? none] as const;
}
