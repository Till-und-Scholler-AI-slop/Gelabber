import { useId } from "react";

import { ForumIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatFromNow } from "../i18n/format.ts";
import type { PostCard } from "./types.ts";
import { usePostTitle } from "./usePostTitle.ts";
import "./forums.css";

/** The posts a search found by their title, above the messages. */
export function PostHits({
  posts,
  hiddenIn,
  onOpen,
}: {
  posts: readonly PostCard[];
  /** The forum of a post whose title waits for the forum's content notice
   * (GEL-264). */
  hiddenIn?: (post: PostCard) => string | undefined;
  onOpen: ((post: PostCard) => void) | undefined;
}) {
  const t = useT(forums);
  const ts = useT(servers);
  const titleOf = usePostTitle();
  const heading = useId();
  if (posts.length === 0 || !onOpen) return null;
  return (
    <section className="post-hits" aria-labelledby={heading}>
      <h2 id={heading} className="ui-label">
        {t("list.posts")}
      </h2>
      <ul>
        {posts.map((post) => {
          const hidden = hiddenIn?.(post);
          return (
            <li key={post.id}>
              <button type="button" onClick={() => onOpen(post)}>
                <ForumIcon size={16} />
                <strong>{hidden ?? titleOf(post)}</strong>
                {hidden === undefined ? null : (
                  <span>{ts("contentNotice.hidden")}</span>
                )}
                <time dateTime={post.last_activity_at}>
                  {formatFromNow(post.last_activity_at)}
                </time>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
