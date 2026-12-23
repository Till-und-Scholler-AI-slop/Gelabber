import { useRef, useState, type KeyboardEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { MediaTile } from "./MediaTile.tsx";
import type { PostCard } from "./types.ts";

/** The place an arrow key leads to in a grid of `count` tiles; the same one at
 * its edges. */
function stepped(key: string, at: number, columns: number, count: number) {
  const last = count - 1;
  switch (key) {
    case "ArrowLeft":
      return Math.max(0, at - 1);
    case "ArrowRight":
      return Math.min(last, at + 1);
    case "ArrowUp":
      return at < columns ? at : at - columns;
    case "ArrowDown": {
      const rowOf = (place: number) => Math.floor(place / columns);
      return rowOf(at) === rowOf(last) ? at : Math.min(last, at + columns);
    }
    case "Home":
      return 0;
    case "End":
      return last;
    default:
      return null;
  }
}

/** The posts of a media channel (GEL-276): one stop for Tab, and the arrow
 * keys lead through the tiles. */
export function MediaGrid({
  posts,
  unread,
  covered,
}: {
  posts: readonly PostCard[];
  unread: (post: PostCard) => number;
  /** The channel is marked Spoiler: every tile is blurred. */
  covered: boolean;
}) {
  const t = useT(forums);
  const list = useRef<HTMLUListElement>(null);
  const [current, setCurrent] = useState<string>();
  const stop = posts.some((post) => post.id === current)
    ? current
    : posts[0]?.id;
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    const tiles = [...(list.current?.querySelectorAll("a") ?? [])];
    const at = tiles.findIndex((tile) => tile === document.activeElement);
    if (at < 0) return;
    const top = tiles[0]!.getBoundingClientRect().top;
    const below = tiles.findIndex(
      (tile) => tile.getBoundingClientRect().top > top + 1,
    );
    const columns = below < 0 ? tiles.length : below;
    const next = stepped(event.key, at, columns, tiles.length);
    if (next === null) return;
    event.preventDefault();
    tiles[next]!.focus();
  };
  return (
    <ul
      ref={list}
      className="media-grid"
      aria-label={t("list.posts")}
      onKeyDown={onKeyDown}
    >
      {posts.map((post) => (
        <li key={post.id}>
          <MediaTile
            post={post}
            unread={unread(post)}
            covered={covered}
            tabIndex={post.id === stop ? 0 : -1}
            onFocus={() => setCurrent(post.id)}
          />
        </li>
      ))}
    </ul>
  );
}
