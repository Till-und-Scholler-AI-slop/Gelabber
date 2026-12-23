// Every message the account saved, the newest bookmark first, with what can
// be done about each. A message that was deleted or that the account no
// longer sees says only that.

import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { BotLabel } from "../components/BotLabel.tsx";
import { ClockIcon, PaperclipIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { formatFull, formatWhen } from "../components/messageTime.ts";
import { personName } from "../components/personName.ts";
import { NO_SERVER_EMOJI } from "../components/serverEmojiContext.ts";
import { Button } from "../components/ui/Button.tsx";
import { useConversationName } from "../dms/group.ts";
import { useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { useLocalDay } from "../lib/localDay.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { messageExcerpt, type Names } from "../messages/excerpt.ts";
import { useContentHidden } from "../messages/hiddenContent.ts";
import { mentionRoles } from "../messages/mentions.ts";
import { useOpenMessage } from "../messages/messageNotices.ts";
import { attachmentLabel } from "../messages/voiceMessage.ts";
import { formatSendAt } from "../scheduled/times.ts";
import { useServerDetails } from "../servers/queries.ts";
import { starterName } from "../servers/starterNames.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { Bookmark, Saved } from "./api.ts";
import { askReminder, closeSaved } from "./dialogStore.ts";
import {
  changeBookmark,
  useBookmarks,
  type BookmarkChange,
} from "./queries.ts";
import "./bookmarks.css";
import { postName } from "../forums/postName.ts";

export function SavedList() {
  const t = useT(chat);
  const tc = useT(common);
  const { data: rows, isError, isFetching, refetch } = useBookmarks();
  const list = useRef<HTMLDivElement>(null);
  // Their members, roles and channels name the mentions in the excerpts.
  const details = useServerDetails([
    ...new Set(rows?.flatMap((row) => row.saved?.server_id ?? []) ?? []),
  ]);
  return (
    <div ref={list} tabIndex={-1} className="saved">
      {isError ? (
        <LoadError
          message={t("list.failed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : null}
      {rows === undefined ? (
        isError ? null : (
          <p className="saved-note">{tc("loading")}</p>
        )
      ) : rows.length === 0 ? (
        <p className="saved-note">{t("bookmarks.empty")}</p>
      ) : (
        <ul className="saved-list">
          {rows.map((bookmark) => (
            <li key={bookmark.message_id}>
              <SavedRow
                bookmark={bookmark}
                detail={details.find(
                  (server) => server.id === bookmark.saved?.server_id,
                )}
                onLeft={() =>
                  // The button that had the focus goes with the row.
                  list.current?.focus({ preventScroll: true })
                }
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function SavedRow({
  bookmark,
  detail,
  onLeft,
}: {
  bookmark: Bookmark;
  /** The message's server, once it is loaded. */
  detail: ServerDetail | undefined;
  onLeft: () => void;
}) {
  const t = useT(chat);
  const client = useQueryClient();
  const groupName = useSavedGroupName();
  const openMessage = useOpenMessage();
  const [busy, setBusy] = useState<BookmarkChange["do"] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // "Heute" and "Morgen" move on at midnight.
  useLocalDay();
  const { message_id, remind_at, due, saved } = bookmark;
  const hidden = useSavedHidden(saved);

  const change = async (what: BookmarkChange) => {
    const stamp = takeStamp();
    if (busy || !stamp) return;
    setBusy(what.do);
    setError(null);
    try {
      await changeBookmark(client, stamp, message_id, what);
      if (stampHolds(stamp) && what.do === "remove") onLeft();
    } catch (failed) {
      if (!stampHolds(stamp)) return;
      setError(
        failed instanceof ApiError
          ? apiErrorMessage(failed)
          : t("bookmarks.notSaved"),
      );
    } finally {
      setBusy(null);
    }
  };

  return (
    <article className="saved-row">
      <header className="saved-head">
        <span className="saved-place">
          {saved ? placeName(saved, groupName, hidden) : t("bookmarks.gone")}
        </span>
        {remind_at ? (
          <time
            dateTime={remind_at}
            title={formatFull(remind_at)}
            className={`saved-reminder${due ? " is-due" : ""}`}
          >
            <ClockIcon size={13} />
            {t(due ? "bookmarks.due" : "bookmarks.reminderSet", {
              when: formatSendAt(remind_at, new Date()),
            })}
          </time>
        ) : null}
      </header>
      {saved ? <SavedMessage saved={saved} detail={detail} /> : null}
      {error ? (
        <p role="alert" className="saved-error">
          {error}
        </p>
      ) : null}
      <div className="saved-actions">
        {saved ? (
          <>
            <Button
              size="sm"
              onClick={() => {
                closeSaved();
                openMessage(
                  {
                    channel: saved.message.channel_id,
                    server: saved.server_id,
                    voiceChat: saved.channel_kind === "voice",
                  },
                  message_id,
                );
              }}
            >
              {t("pane.jump")}
            </Button>
            {remind_at ? (
              <Button
                size="sm"
                variant="ghost"
                pending={busy === "remind"}
                disabled={busy !== null}
                onClick={() => void change({ do: "remind", remindAt: null })}
              >
                {t("bookmarks.done")}
              </Button>
            ) : null}
            <Button
              size="sm"
              variant="ghost"
              disabled={busy !== null}
              onClick={() => askReminder(message_id, remind_at)}
            >
              {t(remind_at ? "bookmarks.changeReminder" : "bookmarks.remindMe")}
            </Button>
          </>
        ) : null}
        <Button
          size="sm"
          variant="ghost"
          pending={busy === "remove"}
          disabled={busy !== null}
          onClick={() => void change({ do: "remove" })}
        >
          {t("bookmarks.remove")}
        </Button>
      </div>
    </article>
  );
}

/** A saved group message's place: its name, else the names of its members
 *  as the DM list has them, else "Gruppe". */
function useSavedGroupName(): (saved: Saved) => string {
  const t = useT(chat);
  const { data: conversations } = useDms();
  const name = useConversationName();
  return (saved) => {
    if (saved.channel_name) return saved.channel_name;
    const group = conversations?.find(
      (row) => row.id === saved.message.channel_id,
    );
    return group ? name(group) : t("schedule.group");
  };
}

/** Whether its content warning is not confirmed yet (GEL-264). */
const useSavedHidden = (saved: Saved | null) =>
  useContentHidden(
    saved && saved.server_id,
    saved && (saved.forum_id ?? saved.message.channel_id),
  );

function placeName(
  saved: Saved,
  groupName: (saved: Saved) => string,
  hidden: boolean,
): string {
  if (saved.channel_kind === "group") return groupName(saved);
  if (saved.channel_kind === "dm")
    return saved.peer ? `@${personName(saved.peer)}` : "";
  const name = saved.channel_name ?? "";
  const channel = saved.forum_name
    ? postName(saved.forum_name, hidden ? "" : name)
    : `#${starterName(name, saved.channel_starter_key)}`;
  return `${channel} · ${saved.server_name}`;
}

/** Who wrote it and when, and the message in short. */
function SavedMessage({
  saved,
  detail,
}: {
  saved: Saved;
  detail: ServerDetail | undefined;
}) {
  const t = useT(chat);
  const ts = useT(serverTexts);
  const names = useNames(saved, detail);
  const { message } = saved;
  const hidden = useSavedHidden(saved);
  if (hidden) return <p className="saved-text">{ts("contentNotice.hidden")}</p>;
  const text = messageExcerpt(message, names);
  // A voice message is named by its excerpt already.
  const files = message.attachments.filter((file) => !file.voice);
  return (
    <>
      <p className="saved-author">
        <strong>
          {personName(message.author)}
          <BotLabel of={message.author} />
        </strong>
        <time
          dateTime={message.created_at}
          title={formatFull(message.created_at)}
        >
          {formatWhen(message.created_at)}
        </time>
      </p>
      {text ? <p className="saved-text">{text}</p> : null}
      {files.length > 0 ? (
        <ul className="saved-files">
          {files.map((file) => (
            <li key={file.id}>
              <PaperclipIcon size={13} />
              <span>
                {file.spoiler ? t("attachment.spoiler") : attachmentLabel(file)}
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </>
  );
}

/** Whom and what the excerpt's mentions name, as far as it is known here. */
function useNames(saved: Saved, detail: ServerDetail | undefined): Names {
  const self = useSession((state) => state.user);
  if (detail)
    return {
      members: detail.members.map(({ user_id, name }) => ({
        id: user_id,
        name,
      })),
      roles: mentionRoles(detail),
      channels: channelOptions(detail),
      emoji: detail.emoji,
    };
  return {
    members: [saved.peer, self].flatMap((person) =>
      person ? [{ id: person.id, name: person.name }] : [],
    ),
    roles: [],
    channels: [],
    emoji: NO_SERVER_EMOJI,
  };
}
