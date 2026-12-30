import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import { useBlockedIds } from "../blocks/queries.ts";
import { BackIcon, LockIcon } from "../components/Icons.tsx";
import { MemberPanelToggle } from "../components/MemberPanel.tsx";
import { notify } from "../components/toasts.ts";
import { Badge } from "../components/ui/Badge.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { TextChat } from "../pages/TextChat.tsx";
import { can } from "../servers/permissions.ts";
import { usePreview } from "../servers/preview.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { LiveHint } from "../voice/LiveHint.tsx";
import { getGateway } from "../ws/client.ts";
import { PostMedia } from "./PostMedia.tsx";
import { PostTagsDialog, PostTitleDialog } from "./PostDialogs.tsx";
import { PostTitleMenu, type PostPart } from "./PostMenu.tsx";
import { useOnScreen } from "./useOnScreen.ts";
import { TagChips } from "./TagChips.tsx";
import type { PostCard } from "./types.ts";
import { usePostChange } from "./usePostChange.ts";
import { usePostTitle } from "./usePostTitle.ts";
import "./forums.css";

const NO_TAGS = [] as const;

/** Leads to the forum, once, and says that the post is gone: deleted here or
 * by someone else. */
function useLeaveOnceGone(
  server: ServerDetail,
  post: PostCard,
  gone: boolean,
): () => void {
  const t = useT(forums);
  const navigate = useNavigate();
  const title = usePostTitle()(post);
  const left = useRef(false);
  const leave = () => {
    if (left.current) return;
    left.current = true;
    notify(t("post.gone", { title }));
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: post.forum_id },
      replace: true,
    });
  };
  const deleted = useEffectEvent((id: string) => {
    if (id === post.id) leave();
  });
  useEffect(
    () => getGateway().onPost((frame) => frame.x && deleted(frame.p)),
    [],
  );
  useEffect(() => {
    if (gone) deleted(post.id);
  }, [gone, post.id]);
  return leave;
}

/** A post of a forum: a chat under its title. */
export function PostPage({
  server,
  forum,
  post,
  gone,
}: {
  server: ServerDetail;
  forum: Channel;
  post: PostCard;
  /** The server does not have it any more. */
  gone: boolean;
}) {
  const t = useT(forums);
  const leave = useLeaveOnceGone(server, post, gone);
  const { change } = usePostChange(post);
  const preview = usePreview(server.id) !== null;
  const tags = forum.tags ?? NO_TAGS;
  const name = usePostTitle()(post);
  // A blocked person's files stay folded with their message.
  const blocked = useBlockedIds().has(post.author.id);
  const staged = !blocked && Boolean(post.media?.length);
  const [headingShown, heading] = useOnScreen();
  const [editing, setEditing] = useState<PostPart | null>(null);
  const titled = preview ? (
    name
  ) : (
    <PostTitleMenu
      name={name}
      server={server}
      forum={forum}
      post={post}
      onEdit={setEditing}
      onDeleted={leave}
    />
  );
  const title = (
    <>
      <div className="lr-channel-title post-title">
        <span className="lr-channel-title-server">{server.name}</span>
        <span className="lr-channel-title-name">
          <Link
            to="/s/$serverId/c/$channelId"
            params={{ serverId: server.id, channelId: forum.id }}
            className="post-title__back"
            aria-label={t("post.back", { forum: forum.name })}
            title={t("post.back", { forum: forum.name })}
          >
            <BackIcon size={18} />
            <span>{forum.name}</span>
          </Link>
          {/* The large title stands at the top of the page: the header has it
              once that is scrolled away. */}
          <h1 className={headingShown ? "sr-only" : undefined}>
            {headingShown ? name : titled}
          </h1>
          {post.closed ? <Badge>{t("card.closed")}</Badge> : null}
        </span>
      </div>
    </>
  );
  return (
    <>
      <TextChat
        server={server}
        channel={forum}
        title={title}
        notice={
          <>
            <LiveHint server={server} />
            {staged ? <PostMedia post={post} /> : null}
          </>
        }
        actions={<MemberPanelToggle />}
        post={{
          id: post.id,
          title: name,
          filesAbove: staged ? post.first_message_id : null,
          following: post.following,
          searchLabel: t("post.here"),
          begin: (
            <div className="lr-history-start">
              <h2 ref={heading}>{titled}</h2>
              <TagChips tags={tags} ids={post.tag_ids} />
            </div>
          ),
          closed: post.closed ? (
            <div className="post-closed">
              <LockIcon size={16} />
              <p>{t("post.closed")}</p>
              {can(server, "manage_messages") && !preview ? (
                <Button
                  size="sm"
                  onClick={() => void change({ closed: false })}
                >
                  {t("post.open")}
                </Button>
              ) : null}
            </div>
          ) : null,
        }}
      />
      {/* Outside the title, which moves to the header while the page scrolls. */}
      <PostTitleDialog
        post={post}
        forum={forum}
        open={editing === "title"}
        onClose={() => setEditing(null)}
      />
      <PostTagsDialog
        post={post}
        forum={forum}
        open={editing === "tags"}
        onClose={() => setEditing(null)}
      />
    </>
  );
}
