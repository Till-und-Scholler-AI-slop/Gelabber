import { Link } from "@tanstack/react-router";
import { useId, useRef, useState } from "react";

import { useBlockedIds } from "../blocks/queries.ts";
import { playable } from "../components/fileFace.ts";
import {
  ChatIcon,
  FileIcon,
  LockIcon,
  MusicIcon,
  PinIcon,
  PlayIcon,
} from "../components/Icons.tsx";
import { placeholderColour } from "../components/imageBox.ts";
import { Badge } from "../components/ui/Badge.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { useSeen } from "../lib/useSeen.ts";
import { attachmentUrl, thumbnailUrl } from "../messages/api.ts";
import { isAudioType, isImageType, isVideoType } from "../messages/rules.ts";
import { useSpoilersShown } from "../messages/spoilers.ts";
import type { Attachment } from "../messages/types.ts";
import { attachmentLabel } from "../messages/voiceMessage.ts";
import { repliesOf } from "./repliesOf.ts";
import type { PostCard } from "./types.ts";
import { usePostTitle } from "./usePostTitle.ts";

/** A post in a media channel's grid: one link to it. */
export function MediaTile({
  post,
  unread,
  covered,
  tabIndex,
  onFocus,
}: {
  post: PostCard;
  unread: number;
  covered: boolean;
  tabIndex: number;
  onFocus: () => void;
}) {
  const t = useT(forums);
  const tChat = useT(chat);
  const id = useId();
  const blocked = useBlockedIds().has(post.author.id);
  const shown = useSpoilersShown();
  const [first, ...more] = post.media ?? [];
  const hidden = !shown && (covered || first?.spoiler === true);
  const replies = t("card.replies", {
    count: post.reply_count,
    n: repliesOf(post),
  });
  return (
    <Link
      to="/s/$serverId/c/$channelId"
      params={{ serverId: post.server_id, channelId: post.id }}
      className={`media-tile${unread > 0 ? " is-unread" : ""}`}
      aria-label={usePostTitle()(post)}
      aria-describedby={id}
      tabIndex={tabIndex}
      onFocus={onFocus}
    >
      <span id={id} className="sr-only">
        {[
          post.pinned && t("card.pinned"),
          post.closed && t("card.closed"),
          unread > 0 && t("card.unread", { count: unread }),
          blocked
            ? t("card.blocked")
            : hidden
              ? tChat("attachment.spoiler")
              : first && (first.description ?? attachmentLabel(first)),
          replies,
        ]
          .filter(Boolean)
          .join(", ")}
      </span>
      <span className="media-tile__face" aria-hidden="true">
        {blocked ? (
          <span className="media-tile__note">{t("card.blocked")}</span>
        ) : first ? (
          <>
            <Face key={first.id} file={first} hidden={hidden} />
            {hidden ? (
              <span className="media-tile__spoiler">
                {tChat("attachment.spoiler")}
              </span>
            ) : null}
          </>
        ) : null}
        {post.pinned || post.closed ? (
          <span className="media-tile__marks">
            {post.pinned ? <PinIcon size={14} /> : null}
            {post.closed ? <LockIcon size={14} /> : null}
          </span>
        ) : null}
        {more.length > 0 && !blocked ? (
          <span className="media-tile__more">+{more.length}</span>
        ) : null}
        {unread > 0 ? (
          <Badge tone="count" className="media-tile__unread">
            {unread > 99 ? "99+" : unread}
          </Badge>
        ) : null}
      </span>
      <span className="media-tile__line" aria-hidden="true">
        {post.title ? (
          <strong className="media-tile__title">{post.title}</strong>
        ) : null}
        <span className="media-tile__replies" title={replies}>
          <ChatIcon size={14} />
          {repliesOf(post)}
        </span>
      </span>
    </Link>
  );
}

/** What the tile shows of the file: its picture, a video's first one, else an
 * icon with its name; `hidden` blurs the picture and leaves out the name. */
function Face({ file, hidden }: { file: Attachment; hidden: boolean }) {
  const box = useRef<HTMLSpanElement>(null);
  const seen = useSeen(box);
  const [failed, setFailed] = useState(false);
  const type = file.content_type;
  const video = isVideoType(type) && playable("video", type);
  if (failed || !(isImageType(type) || video))
    return (
      <span className="media-tile__file">
        {isAudioType(type) ? <MusicIcon size={36} /> : <FileIcon size={36} />}
        {hidden ? null : <span>{attachmentLabel(file)}</span>}
      </span>
    );
  return (
    <span
      ref={box}
      className={`media-tile__picture${hidden ? " is-hidden" : ""}`}
      style={{ backgroundColor: placeholderColour(file) }}
    >
      {video ? (
        <>
          {seen ? (
            <video
              src={attachmentUrl(file.id)}
              preload="metadata"
              muted
              playsInline
              tabIndex={-1}
              onError={() => setFailed(true)}
            />
          ) : null}
          <span className="media-tile__play">
            <PlayIcon size={20} />
          </span>
        </>
      ) : file.animated && !file.thumbnail ? null : (
        <img
          src={
            file.thumbnail ? thumbnailUrl(file.id, 400) : attachmentUrl(file.id)
          }
          alt=""
          loading="lazy"
          decoding="async"
          onError={() => setFailed(true)}
        />
      )}
    </span>
  );
}
