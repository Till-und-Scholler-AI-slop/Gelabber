// Pictures of a message that arrived just now (GEL-1022). The server makes
// their thumbnails right after the message, so whoever reads along waits for
// them a moment instead of downloading the original, which is many times
// larger. The wait always ends: with the thumbnail, or after THUMBNAIL_WAIT_MS
// without news of one, and then the original loads.

import { create } from "zustand";

import { isImageType } from "./rules.ts";
import type { Attachment, Message } from "./types.ts";

/** An older server, and one whose process that took the message ended,
 *  look for new pictures every 2 s; the rest is for making the thumbnail. */
export const THUMBNAIL_WAIT_MS = 4000;
/** Up to this size the original is hardly larger than its thumbnail. */
const SMALL_ORIGINAL = 200 * 1024;

/** The waits, by attachment id. One whose thumbnail `came` stays until its
 *  timer ends: the page shows the thumbnail only a moment later, and must not
 *  ask for the original in between. */
const waits = create<
  Record<string, { timer: ReturnType<typeof setTimeout>; came: boolean }>
>(() => ({}));

function startWaiting(id: string): void {
  clearTimeout(waits.getState()[id]?.timer);
  const timer = setTimeout(
    () =>
      waits.setState((state) => {
        const rest = { ...state };
        delete rest[id];
        return rest;
      }, true),
    THUMBNAIL_WAIT_MS,
  );
  waits.setState({ [id]: { timer, came: false } });
}

/** An animation plays inline from its original. */
const worthWaiting = (file: Attachment) =>
  isImageType(file.content_type) &&
  !file.thumbnail &&
  !file.animated &&
  file.size > SMALL_ORIGINAL;

/** A message was created live. */
export function awaitThumbnails(message: Message): void {
  for (const file of message.attachments)
    if (worthWaiting(file)) startWaiting(file.id);
}

/** A message changed live. The server makes one thumbnail after the other
 *  and tells of each: every one that came gives the rest more time. */
export function thumbnailsCame(message: Message): void {
  const waited = message.attachments.filter(
    (file) => waits.getState()[file.id]?.came === false,
  );
  if (!waited.some((file) => file.thumbnail)) return;
  for (const file of waited)
    if (file.thumbnail)
      waits.setState((state) => ({
        [file.id]: { ...state[file.id]!, came: true },
      }));
    else startWaiting(file.id);
}

/** Whether the picture's thumbnail is about to come. */
export function useAwaitsThumbnail(file: Attachment): boolean {
  const waiting = waits((state) => state[file.id] !== undefined);
  return waiting && !file.thumbnail;
}
