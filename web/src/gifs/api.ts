// The server's GIF relay (`/api/gifs`). The browser never talks to the
// provider: search goes through the API and so do the GIF bytes.

import { ApiError, api } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { asGif, type Gif } from "../messages/types.ts";

export type GifStatus = {
  enabled: boolean;
  provider: string | null;
  /** This server keeps favourites and takes a GIF together with text
   * (GEL-351). Absent from a server before v0.23, remove in v0.24. */
  favourites?: boolean;
};

/** The GIFs the account keeps, newest first, and how many it may keep. */
export type GifFavourites = { gifs: Gif[]; max: number };

export type GifPage = { gifs: Gif[]; next_page: number | null };

/** What the composer posts: a picker result and the search that found it. */
export type GifPick = { slug: string; query: string; gif: Gif };

export const gifStatus = (signal?: AbortSignal) =>
  api<GifStatus>("/gifs", { signal });

export function gifPage(
  query: string,
  page: number,
  signal?: AbortSignal,
): Promise<GifPage> {
  const search = new URLSearchParams();
  const q = query.trim();
  if (q) search.set("q", q);
  if (page > 1) search.set("page", String(page));
  const encoded = search.toString();
  return api<GifPage>(
    `/gifs/${q ? "search" : "trending"}${encoded ? `?${encoded}` : ""}`,
    { signal },
  );
}

export async function gifFavourites(
  signal?: AbortSignal,
): Promise<GifFavourites> {
  const answer = await api<{ gifs: unknown[]; max: number }>(
    "/gifs/favourites",
    { signal },
  );
  return {
    gifs: answer.gifs.flatMap((gif) => asGif(gif) ?? []),
    max: answer.max,
  };
}

const favouritePath = (slug: string) =>
  `/gifs/favourites/${encodeURIComponent(slug)}`;

export const keepGif = (slug: string) =>
  api<Gif>(favouritePath(slug), { method: "PUT" });

export const dropGif = (slug: string) =>
  api<void>(favouritePath(slug), { method: "DELETE" });

/** A GIF's lasting name, which messages and favourites have: Klipy's search
 *  appends a token of its own (`hello-hi-662--kgmD1VZja`). As the server's
 *  `klipy::base_slug`. */
export function baseSlug(slug: string): string {
  return /^(.+)--[A-Za-z0-9]+$/.exec(slug)?.[1] ?? slug;
}

/** The favourite that is this GIF, from a search, a message or the list. */
export function favouriteOf(
  favourites: readonly Gif[],
  gif: Pick<Gif, "slug">,
): Gif | undefined {
  const base = baseSlug(gif.slug);
  return (
    favourites.find((kept) => kept.slug === gif.slug) ??
    favourites.find((kept) => kept.slug === base)
  );
}

export function gifMediaUrl(url: string): string {
  return `/api/gifs/media?${new URLSearchParams({ url }).toString()}`;
}

/** The box a GIF gets in a message: at most 320 × 240, never upscaled. A
 *  fixed box keeps the row's height before the picture arrives. */
export function gifBox(
  gif: Pick<Gif, "width" | "height">,
  maxWidth = 320,
  maxHeight = 240,
): { width: number; height: number } {
  const scale = Math.min(1, maxWidth / gif.width, maxHeight / gif.height);
  return {
    width: Math.max(1, Math.round(gif.width * scale)),
    height: Math.max(1, Math.round(gif.height * scale)),
  };
}

export function gifLabel(gif: Pick<Gif, "title">): string {
  return gif.title ? `GIF: ${gif.title}` : "GIF";
}

/** "45 s", "2 Min." (rounded up): how long until the next try. */
function waitText(seconds: number): string {
  return seconds < 60
    ? translate(chat, "gif.waitSeconds", { seconds })
    : translate(chat, "gif.waitMinutes", { minutes: Math.ceil(seconds / 60) });
}

/** A failure with a reason of its own. A full budget (the user's own or the
 *  server's GIF quota) says when to try again. */
function namedFailure(error: unknown): string | null {
  if (!(error instanceof ApiError)) return null;
  if (error.code === "rate_limited")
    return error.retryAfter
      ? translate(chat, "gif.rateLimited", {
          seconds: String(error.retryAfter),
        })
      : errorMessage("rate_limited");
  if (error.code === "upstream_quota")
    return error.retryAfter
      ? translate(chat, "gif.quota", { wait: waitText(error.retryAfter) })
      : errorMessage("upstream_quota");
  if (error.code === "upstream_unavailable")
    return errorMessage("upstream_unavailable");
  return null;
}

/** Why a star did not change. */
export function favouriteFailure(error: unknown): string {
  if (error instanceof ApiError && error.code === "not_found")
    return translate(chat, "send.gifGone");
  return (
    namedFailure(error) ??
    (error instanceof ApiError
      ? apiErrorMessage(error)
      : errorMessage("internal"))
  );
}

/** The picker's status line. */
export function gifFeedStatus({
  pending,
  error,
  count,
  query,
}: {
  pending: boolean;
  error: unknown;
  count: number;
  query: string;
}): string {
  if (pending) return translate(chat, "gif.loading");
  if (error) {
    return (
      namedFailure(error) ??
      translate(chat, count === 0 ? "gif.failed" : "gif.moreFailed")
    );
  }
  if (count === 0) return translate(chat, "gif.none");
  return query
    ? translate(chat, "gif.found", { count, query })
    : translate(chat, "gif.trending", { count });
}
