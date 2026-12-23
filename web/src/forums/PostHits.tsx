import { useId } from "react";

import { ForumIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { formatFromNow } from "../i18n/format.ts";
import type { PostCard } from "./types.ts";
import { usePostTitle } from "./usePostTitle.ts";
import "./forums.css";

/** The posts a search found by their title, above the messages. */
export function PostHits({
  posts,
  onOpen,
}: {
  posts: readonly PostCard[];
  onOpen: ((post: PostCard) => void) | undefined;
}) {
  const t = useT(forums);
  const titleOf = usePostTitle();
  const heading = useId();
  if (posts.length === 0 || !onOpen) return null;
  return (
    <section className="post-hits" aria-labelledby={heading}>
      <h2 id={heading} className="ui-label">
        {t("list.posts")}
      </h2>
      <ul>
        {posts.map((post) => (
          <li key={post.id}>
            <button type="button" onClick={() => onOpen(post)}>
              <ForumIcon size={16} />
              <strong>{titleOf(post)}</strong>
              <time dateTime={post.last_activity_at}>
                {formatFromNow(post.last_activity_at)}
              </time>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
