import { Link } from "@tanstack/react-router";
import { useId } from "react";

import { useBlockedIds } from "../blocks/queries.ts";
import { Avatar } from "../components/Avatar.tsx";
import { ChatIcon, LockIcon, PinIcon } from "../components/Icons.tsx";
import { useMentions } from "../components/mentionContext.ts";
import { useServerEmoji } from "../components/serverEmojiContext.ts";
import { Badge } from "../components/ui/Badge.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { formatFromNow } from "../i18n/format.ts";
import { plainText } from "../messages/markdown.ts";
import { readableMentions } from "../messages/mentions.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { TagChips } from "./TagChips.tsx";
import { repliesOf } from "./repliesOf.ts";
import type { ForumTag, PostCard } from "./types.ts";

/** A post in its forum's list: one link to it. */
export function ForumCard({
  post,
  tags,
  unread,
  now,
}: {
  post: PostCard;
  tags: readonly ForumTag[];
  unread: number;
  now: Date;
}) {
  const t = useT(forums);
  const title = useId();
  const line = useId();
  const when = useId();
  const pinned = useId();
  const closed = useId();
  const replies = useId();
  const blocked = useBlockedIds().has(post.author.id);
  const author = useShownPerson()(post.author);
  const { members, roles, channels } = useMentions();
  const emoji = useServerEmoji();
  const excerpt =
    post.excerpt &&
    readableMentions(plainText(post.excerpt), members, roles, channels, emoji);
  const text = blocked
    ? t("card.blocked")
    : excerpt || (post.files > 0 ? t("card.files", { count: post.files }) : "");
  return (
    <Link
      to="/s/$serverId/c/$channelId"
      params={{ serverId: post.server_id, channelId: post.id }}
      className={`forum-card${unread > 0 ? " is-unread" : ""}`}
      aria-labelledby={title}
      aria-describedby={[
        ...(post.pinned ? [pinned] : []),
        ...(post.closed ? [closed] : []),
        line,
        when,
        replies,
      ].join(" ")}
    >
      <Avatar
        id={post.author.id}
        name={author.name}
        url={blocked ? null : author.avatarUrl}
        decorative
      />
      <div className="forum-card__body">
        <div className="forum-card__head">
          {post.pinned ? (
            <span id={pinned} role="img" aria-label={t("card.pinned")}>
              <PinIcon size={14} />
            </span>
          ) : null}
          {post.closed ? (
            <span id={closed} role="img" aria-label={t("card.closed")}>
              <LockIcon size={14} />
            </span>
          ) : null}
          <span id={title} className="forum-card__title">
            {post.title}
          </span>
          <TagChips tags={tags} ids={post.tag_ids} />
        </div>
        <p id={line} className="forum-card__text">
          {text ? `${author.name}: ${text}` : author.name}
        </p>
      </div>
      <div className="forum-card__facts">
        <time id={when} dateTime={post.last_activity_at}>
          {formatFromNow(post.last_activity_at, now.getTime())}
        </time>
        {unread > 0 ? (
          <Badge
            id={replies}
            tone="count"
            role="img"
            aria-label={t("card.unread", { count: unread })}
          >
            {unread > 99 ? "99+" : unread}
          </Badge>
        ) : (
          <span
            id={replies}
            role="img"
            className="forum-card__replies"
            aria-label={t("card.replies", {
              count: post.reply_count,
              n: repliesOf(post),
            })}
          >
            <ChatIcon size={14} />
            {repliesOf(post)}
          </span>
        )}
      </div>
    </Link>
  );
}
