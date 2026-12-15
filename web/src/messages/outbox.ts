// Sends that did not go out yet, per account, so a reload keeps them
// (GEL-306). One key per send: two tabs of one account never overwrite each
// other's. Files cannot be kept; only their names are.

import type { GifPick } from "../gifs/api.ts";
import type { SendStage, SendStatus } from "./pending.ts";
import { asGif, asReply, type Reply } from "./types.ts";

export type StoredSend = {
  id: string;
  channelId: string;
  content: string;
  gif?: GifPick;
  reply?: Reply;
  /** Epoch ms: queued sends go in this order. */
  createdAt: number;
  status: SendStatus;
  stage: SendStage;
  error?: string;
  retry: boolean;
  /** Names of the attached files, which a reload loses. */
  files: string[];
};

const prefix = "gelabber:outbox:";
let account: string | null = null;

const accountPrefix = (userId: string) =>
  `${prefix}${encodeURIComponent(userId)}:`;
const key = (userId: string, id: string) =>
  `${accountPrefix(userId)}${encodeURIComponent(id)}`;

function storage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}

// Every status and stage, so a new one cannot be forgotten here.
const STATUSES: Record<SendStatus, true> = {
  sending: true,
  queued: true,
  failed: true,
};
const STAGES: Record<SendStage, true> = {
  presign: true,
  upload: true,
  bind: true,
};
const isStatus = (value: unknown): value is SendStatus =>
  typeof value === "string" && Object.hasOwn(STATUSES, value);
/** A v0.18 tab kept a send whose bind may have been saved as `uncertain`.
 *  The server answers its nonce again with the message it saved, so it
 *  goes again as one that was on its way (remove in v0.20). */
const statusOf = (value: unknown): unknown =>
  value === "uncertain" ? "sending" : value;
const isStage = (value: unknown): value is SendStage =>
  typeof value === "string" && Object.hasOwn(STAGES, value);

/** A stored send, or null when it is not ours or damaged. */
function parse(value: string | null): StoredSend | null {
  if (!value) return null;
  try {
    const raw: unknown = JSON.parse(value);
    if (typeof raw !== "object" || raw === null) return null;
    const send = raw as Record<string, unknown>;
    const status = statusOf(send.status);
    if (
      typeof send.id !== "string" ||
      !send.id.startsWith("tmp:") ||
      typeof send.channelId !== "string" ||
      typeof send.content !== "string" ||
      typeof send.createdAt !== "number" ||
      !isStatus(status) ||
      !isStage(send.stage) ||
      !Array.isArray(send.files)
    )
      return null;
    const pick = send.gif as Partial<GifPick> | undefined;
    const gif = pick && asGif(pick.gif);
    return {
      id: send.id,
      channelId: send.channelId,
      content: send.content,
      gif:
        gif && typeof pick.slug === "string" && typeof pick.query === "string"
          ? { slug: pick.slug, query: pick.query, gif }
          : undefined,
      reply: asReply(send.reply) ?? undefined,
      createdAt: send.createdAt,
      status,
      stage: send.stage,
      error: typeof send.error === "string" ? send.error : undefined,
      retry: send.retry === true,
      files: send.files.filter((name) => typeof name === "string"),
    };
  } catch {
    return null;
  }
}

export function storeSend(userId: string, send: StoredSend): void {
  try {
    storage()?.setItem(key(userId, send.id), JSON.stringify(send));
  } catch {
    /* Storage quota/privacy: the send still goes from this tab. */
  }
}

export function unstoreSend(userId: string, id: string): void {
  try {
    storage()?.removeItem(key(userId, id));
  } catch {
    /* Storage may be disabled. */
  }
}

/** The account's stored sends, oldest first. A damaged one is dropped. */
export function storedSends(userId: string): StoredSend[] {
  const target = storage();
  const own = accountPrefix(userId);
  const sends: StoredSend[] = [];
  try {
    for (const id of Object.keys(target ?? {})) {
      if (!id.startsWith(own)) continue;
      const send = parse(target?.getItem(id) ?? null);
      if (send) sends.push(send);
      else target?.removeItem(id);
    }
  } catch {
    /* Storage may be disabled. */
  }
  return sends.sort((a, b) => a.createdAt - b.createdAt);
}

/** As `bindDraftAccount`: the first session of a tab keeps its account's
 *  stored sends; logout and an account change drop every stored send. */
export function bindOutboxAccount(next: string | null): void {
  const target = storage();
  const retain = next === account ? next : account === null ? next : null;
  const retained = retain ? accountPrefix(retain) : null;
  try {
    for (const id of Object.keys(target ?? {}))
      if (id.startsWith(prefix) && (!retained || !id.startsWith(retained)))
        target?.removeItem(id);
  } catch {
    /* Storage may be disabled. */
  }
  account = next;
}
