import { useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { copyLink } from "../components/copyLink.ts";
import { MoreIcon } from "../components/Icons.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { notifyError } from "../components/toasts.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { useMarkManyRead, useReadState } from "../messages/readState.ts";
import { can, mayPin } from "../servers/permissions.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { useWriting } from "../servers/useWriting.ts";
import { PostTagsDialog, PostTitleDialog } from "./PostDialogs.tsx";
import type { PostCard } from "./types.ts";
import { usePostChange } from "./usePostChange.ts";

/** What the reader may do with a post. */
export function PostMenu({
  server,
  forum,
  post,
  onDeleted,
}: {
  server: ServerDetail;
  forum: Channel;
  post: PostCard;
  onDeleted: () => void;
}) {
  const t = useT(forums);
  const tShell = useT(shell);
  const me = useUserId();
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState<"title" | "tags" | null>(null);
  const { change, follow, remove } = usePostChange(post);
  const markManyRead = useMarkManyRead();
  const { data: rows } = useReadState();
  const { canWrite } = useWriting(server, forum);
  const unread = rows?.some(
    (row) => row.channel_id === post.id && row.unread_count > 0,
  );
  const writes = post.author.id === me && canWrite;
  const moderates = can(server, "manage_messages");
  const entries: MenuEntry[] = [
    {
      kind: "item",
      icon: "check-check",
      label: tShell("rowMenu.markRead"),
      disabled: !unread,
      onSelect: () =>
        void markManyRead({ channel: post.id }).catch((error: unknown) =>
          notifyError(error, tShell("rowMenu.notMarkedRead")),
        ),
    },
    {
      kind: "item",
      icon: post.following ? "bell-off" : "bell",
      label: t(post.following ? "post.unfollow" : "post.follow"),
      onSelect: () => void follow(!post.following),
    },
    {
      kind: "item",
      icon: "link",
      label: tShell("rowMenu.copyLink"),
      onSelect: () =>
        void copyLink(
          conversationPath({ serverId: server.id, channelId: post.id }),
        ),
    },
  ];
  const edits: MenuEntry[] = [];
  if (writes)
    edits.push({
      kind: "item",
      icon: "pencil",
      label: t("post.editTitle"),
      onSelect: () => setEditing("title"),
    });
  if ((writes || moderates) && (forum.tags?.length ?? 0) > 0)
    edits.push({
      kind: "item",
      icon: "tag",
      label: t("post.editTags"),
      onSelect: () => setEditing("tags"),
    });
  if (mayPin(server))
    edits.push({
      kind: "item",
      icon: "pin",
      label: t(post.pinned ? "post.unpin" : "post.pin"),
      onSelect: () => void change({ pinned: !post.pinned }),
    });
  if (moderates)
    edits.push(
      {
        kind: "item",
        icon: "lock",
        label: t(post.closed ? "post.reopen" : "post.close"),
        onSelect: () => void change({ closed: !post.closed }),
      },
      {
        kind: "item",
        icon: "trash",
        danger: true,
        label: t("post.delete"),
        onSelect: () =>
          void remove().then((deleted) => {
            if (deleted) onDeleted();
          }),
      },
    );
  if (edits.length > 0) entries.push({ kind: "separator" }, ...edits);
  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        label={t("post.menu")}
        icon={<MoreIcon size={18} />}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
      />
      <RowMenu
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={t("post.menu")}
        entries={entries}
      />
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
