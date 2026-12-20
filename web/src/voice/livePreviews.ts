// The preview images of other people's Lives (GEL-222), in memory and only
// while something shows them: a picture is asked for when it is about to
// show and again on each `lp` while it does, and goes with its Live.

import { create } from "zustand";

import { apiBlob, ApiError } from "../api/client.ts";
import type { LivePreviewFrame } from "../ws/protocol.ts";
import { useVoiceRoster } from "./roster.ts";

/** The server keeps a picture this long; none older is shown. */
export const PREVIEW_LIFE_MS = 120_000;

export type LiveOf = { serverId: string; channelId: string; userId: string };

export const livePreviewKey = ({ serverId, channelId, userId }: LiveOf) =>
  `${serverId}/${channelId}/${userId}`;

/** livePreviewKey → the picture's address, while there is one. */
export const useLivePreviews = create<Record<string, string>>(() => ({}));

type Entry = {
  of: LiveOf;
  /** How many places show it. */
  viewers: number;
  live: boolean;
  /** When the Live began, once the roster says. */
  since: number | undefined;
  /** `n` of the newest picture heard of. */
  newest: number;
  /** The server's newest answer is here or on its way: no need to ask. */
  asked: boolean;
  request: AbortController | null;
  expiry: ReturnType<typeof setTimeout> | undefined;
};

const entries = new Map<string, Entry>();

const liveOf = ({ serverId, channelId, userId }: LiveOf) =>
  useVoiceRoster.getState().live[serverId]?.[channelId]?.[userId];

function setPicture(entry: Entry, url: string | null): void {
  const key = livePreviewKey(entry.of);
  const { [key]: before, ...rest } = useLivePreviews.getState();
  if (!before && !url) return;
  useLivePreviews.setState(url ? { ...rest, [key]: url } : rest, true);
  if (before) URL.revokeObjectURL(before);
}

function drop(entry: Entry): void {
  entry.request?.abort();
  entry.request = null;
  clearTimeout(entry.expiry);
  setPicture(entry, null);
}

async function decoded(url: string): Promise<void> {
  const image = new Image();
  image.src = url;
  await image.decode();
}

async function load(entry: Entry): Promise<void> {
  entry.request?.abort();
  const request = new AbortController();
  entry.request = request;
  entry.asked = true;
  const { channelId, userId } = entry.of;
  let url: string | null = null;
  try {
    const picture = await apiBlob(
      `/channels/${channelId}/live-preview/${userId}`,
      { signal: request.signal },
    );
    url = URL.createObjectURL(picture);
    // The one before stays until this one can be drawn.
    await decoded(url);
    // Another Live, a newer picture or none since: this one is not shown.
    if (entry.request !== request) throw request.signal.reason;
    setPicture(entry, url);
    clearTimeout(entry.expiry);
    entry.expiry = setTimeout(() => {
      entry.asked = false;
      drop(entry);
    }, PREVIEW_LIFE_MS);
  } catch (error) {
    if (url) URL.revokeObjectURL(url);
    if (entry.request !== request) return;
    if (error instanceof ApiError && error.status === 404) drop(entry);
    else entry.asked = false;
  }
  entry.request = null;
}

/** Shows the picture of a running Live in one more place, until the
 * returned function is called. */
export function showLivePreview(of: LiveOf): () => void {
  const key = livePreviewKey(of);
  const live = liveOf(of);
  const entry: Entry = entries.get(key) ?? {
    of,
    viewers: 0,
    live: Boolean(live),
    since: live?.since,
    newest: 0,
    asked: false,
    request: null,
    expiry: undefined,
  };
  entries.set(key, entry);
  entry.viewers += 1;
  if (!entry.asked && entry.live) void load(entry);
  return () => {
    entry.viewers -= 1;
  };
}

/** An `lp` frame: a new picture, or none any more. */
export function onLivePreviewFrame(frame: LivePreviewFrame): void {
  const entry = entries.get(
    livePreviewKey({ serverId: frame.s, channelId: frame.c, userId: frame.u }),
  );
  if (!entry) return;
  if (frame.n === undefined) {
    entry.asked = true;
    drop(entry);
  } else if (frame.n > entry.newest) {
    entry.newest = frame.n;
    renew(entry);
  }
}

/** Asks again for what shows; the rest is asked for when it shows next. */
function renew(entry: Entry): void {
  entry.asked = false;
  if (entry.viewers > 0 && entry.live) void load(entry);
}

/** The gateway is back: the frames sent meanwhile are lost. */
export function renewLivePreviews(): void {
  for (const entry of entries.values()) renew(entry);
}

// A picture belongs to one Live: it goes when that ends, and when a snapshot
// shows that another one took its place. Signing out empties the roster.
useVoiceRoster.subscribe((state, before) => {
  if (state.live === before.live) return;
  for (const [key, entry] of entries) {
    const live = liveOf(entry.of);
    const same =
      live !== undefined &&
      (entry.since === undefined ||
        live.since === undefined ||
        entry.since === live.since);
    const began = live !== undefined && !(entry.live && same);
    if (!same) drop(entry);
    entry.live = live !== undefined;
    entry.since = live?.since;
    if (began) renew(entry);
    else if (!live && entry.viewers === 0) entries.delete(key);
  }
});
