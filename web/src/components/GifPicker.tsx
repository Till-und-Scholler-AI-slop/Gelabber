import { useId, useRef, useState, type ReactNode } from "react";

import {
  favouriteFailure,
  favouriteOf,
  gifBox,
  gifFeedStatus,
  gifLabel,
  gifMediaUrl,
  type GifPick,
} from "../gifs/api.ts";
import { useGifFavourites, useGifFeed, useStarGif } from "../gifs/queries.ts";
import { errorMessage } from "../auth/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import type { Gif } from "../messages/types.ts";
import { StarIcon } from "./Icons.tsx";
import { useDebouncedValue } from "./useDebouncedValue.ts";
import { Input } from "./ui/Input.tsx";

/** One GIF rendition through the server relay. With `playing` off it shows
 *  the first frame; without one, or when it does not load (Klipy removed
 *  it), a labelled placeholder. */
export function GifImage({
  gif,
  playing,
  alt,
  width,
  height,
  fit = "contain",
}: {
  gif: Gif;
  playing: boolean;
  alt: string;
  width?: number;
  height?: number;
  fit?: "contain" | "cover";
}) {
  const src = playing ? gif.url : gif.still;
  const [broken, setBroken] = useState<string | null>(null);
  if (!src || src === broken)
    return (
      <span
        className="lr-gif-placeholder"
        role="img"
        aria-label={alt}
        style={{ width, height }}
      >
        GIF{/* i18n-ok */}
      </span>
    );
  return (
    <img
      src={gifMediaUrl(src)}
      alt={alt}
      width={width}
      height={height}
      decoding="async"
      loading="lazy"
      draggable={false}
      onError={() => setBroken(src)}
      style={{ objectFit: fit }}
    />
  );
}

/** A GIF in a message. Plays in place unless `reduced`; then the first
 *  frame, animated while hovered. It is always a pause/play toggle, so
 *  animation that starts on its own can be stopped (WCAG 2.2.2). */
export function GifMessageButton({
  gif,
  reduced,
}: {
  gif: Gif;
  reduced: boolean;
}) {
  const t = useT(chat);
  const [chosen, setChosen] = useState<boolean | null>(null);
  const [hover, setHover] = useState(false);
  const playing = chosen ?? (!reduced || hover);
  const box = gifBox(gif);
  const label = gifLabel(gif);
  return (
    <button
      type="button"
      className="lr-message-gif"
      data-picture={gif.url}
      style={{ width: box.width, height: box.height }}
      // A neutral name: the pressed state already says whether it plays.
      aria-label={t("gif.animationLabel", { label })}
      aria-pressed={playing}
      title={gif.title || undefined}
      onClick={() => setChosen(!playing)}
      onPointerEnter={() => setHover(true)}
      onPointerLeave={() => setHover(false)}
    >
      <GifImage
        gif={gif}
        playing={playing}
        alt={label}
        width={box.width}
        height={box.height}
      />
      {playing ? null : (
        <span className="lr-message-gif-badge" aria-hidden="true">
          GIF{/* i18n-ok */}
        </span>
      )}
    </button>
  );
}

/** Keeps the GIF at hand, or lets a favourite go (GEL-351). Shown only once
 *  the list is read. With a full list the star says so instead of dropping
 *  the oldest. */
export function GifStar({
  gif,
  onFailed,
}: {
  gif: Gif;
  /** Says why it did not work; null: it is being tried again. */
  onFailed: (text: string | null) => void;
}) {
  const t = useT(chat);
  const favourites = useGifFavourites();
  const star = useStarGif((error) => onFailed(favouriteFailure(error)));
  if (!favourites.ready) return null;
  const kept = favouriteOf(favourites.gifs, gif);
  const full = !kept && favourites.full;
  const label = t(kept ? "gif.unstar" : "gif.star");
  const reason = full ? errorMessage("gif_favourites_full") : undefined;
  return (
    <button
      type="button"
      className={kept ? "lr-gif-star is-kept" : "lr-gif-star"}
      title={reason ?? label}
      aria-label={t("gif.starLabel", { label: gifLabel(gif) })}
      aria-pressed={kept !== undefined}
      // Focusable while full, so the reason can be read.
      aria-disabled={full ? "true" : undefined}
      aria-description={reason}
      onClick={() => {
        onFailed(reason ?? null);
        if (!full) star.mutate({ gif: kept ?? gif, keep: !kept });
      }}
    >
      <StarIcon size={16} fill={kept ? "currentColor" : "none"} />
    </button>
  );
}

/** Typing pauses this long before a search goes out. Search, trending and
 *  "more" share the server's per-user GIF budget. */
const SEARCH_DEBOUNCE_MS = 550;

/** The longest search the server takes. */
const SEARCH_MAX = 100;

/** Favourites shown before "show all": two rows of the wide picker, so the
 *  topics and trending GIFs stay in reach below a long list. */
const FAVOURITES_SHOWN = 6;

/** The tiles that help to browse. The word is the search it runs: a fixed
 *  list costs none of the provider's quota until one is clicked. */
const TOPICS = [
  "gif.topicHello",
  "gif.topicLol",
  "gif.topicLove",
  "gif.topicYes",
  "gif.topicNo",
  "gif.topicThanks",
  "gif.topicParty",
  "gif.topicSad",
] as const;

export default function GifPicker({
  search = "",
  onSelect,
}: {
  /** What it opens with in the search field. */
  search?: string;
  onSelect: (pick: GifPick) => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const id = useId();
  const searchField = useRef<HTMLInputElement>(null);
  const [input, setInput] = useState(() => search.slice(0, SEARCH_MAX));
  const [topic, setTopic] = useState("");
  const typed = input.trim();
  const settled = useDebouncedValue(typed, SEARCH_DEBOUNCE_MS);
  // Only typing waits: a topic and the emptied field answer at once.
  const query = typed === topic || typed === "" ? typed : settled;
  const feed = useGifFeed(query, true);
  const favourites = useGifFavourites().gifs;
  const [allShown, setAllShown] = useState(false);
  const [starFailure, setStarFailure] = useState<string | null>(null);
  const gifs = feed.data?.pages.flatMap((page) => page.gifs) ?? [];
  const status = gifFeedStatus({
    pending: feed.isPending,
    error: feed.isError ? feed.error : null,
    count: gifs.length,
    query,
  });
  const tiles = (list: Gif[], search: string) =>
    list.map((gif, index) => (
      <GifTile
        key={`${gif.slug}:${index}`}
        gif={gif}
        onSelect={() => onSelect({ slug: gif.slug, query: search, gif })}
        onStarFailed={setStarFailure}
      />
    ));
  return (
    <div className="lr-gif-picker flex flex-col gap-3">
      <label htmlFor={`${id}-search`} className="text-sm font-medium">
        {t("gif.search")}
      </label>
      <Input
        ref={searchField}
        id={`${id}-search`}
        type="search"
        value={input}
        onChange={(event) => setInput(event.target.value)}
        // Klipy's attribution rule asks for exactly this placeholder.
        placeholder="Search KLIPY" // i18n-ok
        maxLength={SEARCH_MAX}
        autoFocus
        enterKeyHint="search"
      />
      <p role="status" className="text-xs text-neutral-500">
        {status}
      </p>
      <p role="alert" className="lr-field-error lr-gif-star-failure">
        {starFailure}
      </p>
      {feed.isError && gifs.length === 0 ? (
        <button
          type="button"
          onClick={() => void feed.refetch()}
          className="rounded border px-3 py-2 text-sm"
        >
          {tc("tryAgain")}
        </button>
      ) : null}
      <div className="lr-gif-scroll">
        {query === "" ? (
          <>
            {favourites.length > 0 ? (
              <GifSection title={t("gif.favourites")}>
                <div className="lr-gif-grid">
                  {tiles(
                    allShown
                      ? favourites
                      : favourites.slice(0, FAVOURITES_SHOWN),
                    "",
                  )}
                </div>
                {favourites.length > FAVOURITES_SHOWN ? (
                  <button
                    type="button"
                    aria-expanded={allShown}
                    onClick={() => setAllShown(!allShown)}
                    className="lr-gif-more"
                  >
                    {allShown
                      ? t("gif.fewerFavourites")
                      : t("gif.allFavourites", { count: favourites.length })}
                  </button>
                ) : null}
              </GifSection>
            ) : null}
            <GifSection title={t("gif.topics")}>
              <div className="lr-gif-topics">
                {TOPICS.map((key) => (
                  <button
                    key={key}
                    type="button"
                    className="lr-gif-topic"
                    onClick={() => {
                      setTopic(t(key));
                      setInput(t(key));
                      // The tile goes with the search it starts.
                      searchField.current?.focus();
                    }}
                  >
                    {t(key)}
                  </button>
                ))}
              </div>
            </GifSection>
            <GifSection title={t("gif.trendingTitle")}>
              <div className="lr-gif-grid">{tiles(gifs, "")}</div>
            </GifSection>
          </>
        ) : (
          <div
            className="lr-gif-grid"
            role="group"
            aria-label={t("gif.gridLabel")}
          >
            {tiles(gifs, query)}
          </div>
        )}
      </div>
      {feed.hasNextPage ? (
        <button
          type="button"
          disabled={feed.isFetchingNextPage}
          onClick={() => void feed.fetchNextPage()}
          className="rounded border px-3 py-2 text-sm"
        >
          {t(feed.isFetchingNextPage ? "gif.loadingMore" : "gif.more")}
        </button>
      ) : null}
      {/* Klipy's attribution, in English as it asks. */}
      <p className="lr-gif-attribution">Powered by KLIPY{/* i18n-ok */}</p>
    </div>
  );
}

function GifSection({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
      <h3 id={id} className="lr-gif-heading">
        {title}
      </h3>
      {children}
    </section>
  );
}

function GifTile({
  gif,
  onSelect,
  onStarFailed,
}: {
  gif: Gif;
  onSelect: () => void;
  onStarFailed: (text: string | null) => void;
}) {
  const reduced = useReducedMotion();
  const [active, setActive] = useState(false);
  return (
    <div className="lr-gif-cell">
      <button
        type="button"
        title={gif.title || undefined}
        aria-label={gifLabel(gif)}
        onClick={onSelect}
        onPointerEnter={() => setActive(true)}
        onPointerLeave={() => setActive(false)}
        onFocus={() => setActive(true)}
        onBlur={() => setActive(false)}
        className="lr-gif-tile"
      >
        <GifImage gif={gif} playing={!reduced || active} alt="" fit="cover" />
      </button>
      <GifStar gif={gif} onFailed={onStarFailed} />
    </div>
  );
}
