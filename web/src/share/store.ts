// What another app shared to the installed app (GEL-348), as it waits on
// this device for a conversation: one share at a time, for ten minutes. The
// service worker puts it here (`keepShare` in public/sw.js); it leaves once
// a composer has it, or with whoever it belongs to.

import { answer, deviceDatabase } from "../lib/database.ts";
import { plainLineBreaks } from "../messages/textFile.ts";

/** A share nobody took for this long is deleted. */
export const SHARE_FOR_MS = 10 * 60 * 1000;

/** As the worker writes it, plus the account it belongs to: the one in use
 * when a page first saw it, or the next to sign in. */
type StoredShare = {
  at: number;
  text: string;
  url: string;
  files: File[];
  owner?: string;
};

const KEY = "waiting";
// Name, version and store as in public/sw.js, which cannot import them.
const inStore = deviceDatabase("gelabber-share", 1, { shares: undefined });

export type Share = {
  /** When it came (ms), which tells one share from the next. */
  at: number;
  /** Its text and address, each once. */
  text: string;
  files: File[];
};

/**
 * The share waiting for `userId`, or for whoever signs in next where that is
 * `null`. Deletes one that is too old, or belongs to another account.
 * `left`: the account that was in use until now, which takes along what it
 * was shared to and nobody had seen yet.
 */
export async function waitingShare(
  userId: string | null,
  left: string | null = null,
  now = Date.now(),
): Promise<Share | null> {
  return inStore(async ({ shares }) => {
    const stored = (await answer(shares.get(KEY))) as StoredShare | undefined;
    if (!stored) return null;
    const owner = stored.owner ?? left;
    if (now - stored.at >= SHARE_FOR_MS || (owner && owner !== userId)) {
      shares.delete(KEY);
      return null;
    }
    if (userId && !owner)
      shares.put({ ...stored, owner: userId } satisfies StoredShare, KEY);
    return {
      at: stored.at,
      text: textOf(stored.text, stored.url),
      files: stored.files,
    };
  });
}

/** Deletes this share; a newer one in its place stays. */
export async function dropShare({ at }: Pick<Share, "at">): Promise<void> {
  await inStore(async ({ shares }) => {
    const stored = (await answer(shares.get(KEY))) as StoredShare | undefined;
    if (stored?.at === at) shares.delete(KEY);
  });
}

/** `text` with `address` below it, unless it names the address already, as
 * Android puts a shared link into the text. */
export function textOf(text: string, address: string): string {
  const body = plainLineBreaks(text).trim();
  const link = address.trim();
  const named = body
    .split(/\s+/)
    .some(
      (word) =>
        word === link || word.replace(/^[("'<]+|[)"'>.,;:!?]+$/g, "") === link,
    );
  return [body, named ? "" : link].filter(Boolean).join("\n");
}
