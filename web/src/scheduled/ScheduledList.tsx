// Every scheduled message of the account, those that could not be sent
// first, with what can be done about each.

import { Link } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useMemo, useRef, useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { confirmAction } from "../components/confirm.ts";
import {
  ClockIcon,
  PaperclipIcon,
  PencilIcon,
  ReplyIcon,
  SendIcon,
  TrashIcon,
} from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MentionContext } from "../components/mentionContext.ts";
import { useMentionRenderer } from "../components/mentionRenderer.tsx";
import { formatFull } from "../components/messageTime.ts";
import { personName } from "../components/personName.ts";
import {
  NO_SERVER_EMOJI,
  ServerEmojiContext,
} from "../components/serverEmojiContext.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { useLocalDay } from "../lib/localDay.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { mentionMembers, mentionRoles } from "../messages/mentions.ts";
import { VOICE_CHAT_FRAGMENT } from "../messages/notify.ts";
import { attachmentLabel } from "../messages/voiceMessage.ts";
import { can } from "../servers/permissions.ts";
import { useServerDetails } from "../servers/queries.ts";
import { membersWhoSee } from "../servers/roles.ts";
import { starterName } from "../servers/starterNames.ts";
import type { ServerDetail } from "../servers/types.ts";
import {
  deleteScheduled,
  sendScheduled,
  updateScheduled,
  type Scheduled,
} from "./api.ts";
import { closeScheduled } from "./dialogStore.ts";
import { changeScheduled, scheduledKey, useScheduled } from "./queries.ts";
import { scheduleFailure } from "./schedule.ts";
import { ScheduledEdit } from "./ScheduledEdit.tsx";
import { TimeDialog } from "./TimeDialog.tsx";
import { formatSendAt } from "./times.ts";
import "../components/smallRow.css";
import "./scheduled.css";
import { useContentHidden } from "../messages/hiddenContent.ts";
import { postName } from "../forums/postName.ts";

const REASONS: Record<string, () => string> = {
  no_access: () => translate(chat, "schedule.reason.noAccess"),
  no_permission: () => translate(chat, "schedule.reason.noPermission"),
  blocked: () => translate(chat, "schedule.reason.blocked"),
  peer_deleted: () => errorMessage("peer_deleted"),
  server_blocked: () => errorMessage("server_blocked"),
  message_request: () => translate(chat, "schedule.reason.messageRequest"),
  account_inactive: () => translate(chat, "schedule.reason.accountInactive"),
  files: () => translate(chat, "schedule.reason.files"),
  too_late: () => translate(chat, "schedule.reason.tooLate"),
};

/** Why it was not sent; a reason this client does not know reads as a
 * refusal. */
const reasonText = (failure: string) =>
  REASONS[failure]?.() ?? translate(chat, "schedule.reason.rejected");

const failedFirst = (a: Scheduled, b: Scheduled) =>
  Number(a.failure === null) - Number(b.failure === null) ||
  Date.parse(a.send_at) - Date.parse(b.send_at);

export function ScheduledList({
  onDirty,
}: {
  onDirty: (dirty: boolean) => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const { data, isError, isFetching, refetch } = useScheduled();
  const list = useRef<HTMLDivElement>(null);
  const [gone, setGone] = useState(false);
  // One text at a time: closing the dialog asks before it drops it.
  const [editing, setEditing] = useState<string | null>(null);
  const rows = [...(data ?? [])].sort(failedFirst);
  // Sent or deleted elsewhere while its text was being changed.
  const lost = editing !== null && !rows.some((row) => row.id === editing);
  // Their members and roles name the mentions in the texts.
  const details = useServerDetails([
    ...new Set(
      rows.flatMap(({ target }) =>
        target.kind === "channel" && target.server_id ? [target.server_id] : [],
      ),
    ),
  ]);
  return (
    <div ref={list} tabIndex={-1} className="scheduled">
      {isError ? (
        <LoadError
          message={t("list.failed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : null}
      <p role="status" className="scheduled-gone">
        {gone || lost ? t("schedule.gone") : null}
      </p>
      {data === undefined ? (
        isError ? null : (
          <p className="scheduled-note">{tc("loading")}</p>
        )
      ) : rows.length === 0 ? (
        <p className="scheduled-note">{t("schedule.empty")}</p>
      ) : (
        <ul className="scheduled-list">
          {rows.map((message) => (
            <li key={message.id}>
              <ScheduledRow
                message={message}
                detail={details.find(
                  (server) =>
                    message.target.kind === "channel" &&
                    server.id === message.target.server_id,
                )}
                editing={editing === message.id}
                canEdit={editing === null || lost}
                onEditing={(open) => setEditing(open ? message.id : null)}
                onDirty={onDirty}
                onStart={() => {
                  setGone(false);
                  if (lost) setEditing(null);
                }}
                onLeft={(meanwhile) => {
                  setGone(meanwhile);
                  // The button that had the focus goes with the row.
                  list.current?.focus({ preventScroll: true });
                }}
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

type Action = "send" | "edit" | "move" | "delete";

function ScheduledRow({
  message,
  detail,
  editing,
  canEdit,
  onEditing,
  onDirty,
  onStart,
  onLeft,
}: {
  message: Scheduled;
  /** The channel's server, once it is loaded. */
  detail: ServerDetail | undefined;
  editing: boolean;
  canEdit: boolean;
  onEditing: (open: boolean) => void;
  onDirty: (dirty: boolean) => void;
  onStart: () => void;
  /** The row is gone; `meanwhile`: not by what was asked of it. */
  onLeft: (meanwhile: boolean) => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const client = useQueryClient();
  const [busy, setBusy] = useState<Action | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [moving, setMoving] = useState(false);
  // "Heute" and "Morgen" move on at midnight.
  useLocalDay();
  const { id, failure } = message;

  /** Whether the request went through. */
  const run = async (
    action: Action,
    request: () => Promise<Scheduled | null>,
  ): Promise<boolean> => {
    const stamp = takeStamp();
    if (busy || !stamp) return false;
    setBusy(action);
    setError(null);
    onStart();
    try {
      const changed = await request();
      if (!stampHolds(stamp)) return false;
      changeScheduled(client, stamp, (rows) =>
        rows.flatMap((row) =>
          row.id !== id ? [row] : changed ? [changed] : [],
        ),
      );
      if (!changed) onLeft(false);
      return true;
    } catch (failed) {
      if (!stampHolds(stamp)) return false;
      if (failed instanceof ApiError && failed.status === 404) {
        const queryKey = scheduledKey(stamp);
        await client.invalidateQueries({ queryKey });
        const left = client.getQueryData<Scheduled[] | null>(queryKey);
        // Still there: sending it found no way into the conversation.
        if (left?.some((row) => row.id === id))
          setError(t("schedule.reason.noAccess"));
        else onLeft(true);
      } else
        setError(
          action === "delete"
            ? failed instanceof ApiError
              ? apiErrorMessage(failed)
              : t("delete.failed")
            : scheduleFailure(failed),
        );
      return false;
    } finally {
      setBusy(null);
    }
  };
  const send = () => run("send", () => sendScheduled(id).then(() => null));
  const remove = async () => {
    const sure = await confirmAction({
      title: t("schedule.deleteTitle"),
      message: t("schedule.deleteMessage"),
      confirmLabel: tc("delete"),
      tone: "danger",
    });
    if (sure) await run("delete", () => deleteScheduled(id).then(() => null));
  };

  return (
    <MentionContext.Provider value={useRowMentions(message, detail)}>
      <ServerEmojiContext.Provider value={detail?.emoji ?? NO_SERVER_EMOJI}>
        <article
          className={`lr-small-row scheduled-row${failure === null ? "" : " is-failed"}`}
        >
          <ClockIcon size={16} />
          <div className="lr-small-row__main">
            <header className="lr-small-row__head">
              <Target message={message} detail={detail} />
              <time
                dateTime={message.send_at}
                title={formatFull(message.send_at)}
              >
                {formatSendAt(message.send_at, new Date())}
              </time>
            </header>
            {message.reply_to ? (
              <p className="scheduled-reply">
                <ReplyIcon size={13} />
                {t("schedule.isReply")}
              </p>
            ) : null}
            {editing ? (
              <ScheduledEdit
                message={message}
                busy={busy === "edit"}
                onDirty={onDirty}
                onCancel={() => onEditing(false)}
                onSave={async (content) => {
                  if (await run("edit", () => updateScheduled(id, { content })))
                    onEditing(false);
                }}
              />
            ) : message.content ? (
              <Text content={message.content} />
            ) : null}
            {message.attachments.length > 0 ? (
              <ul className="scheduled-files">
                {message.attachments.map((file) => (
                  <li key={file.id}>
                    <PaperclipIcon size={13} />
                    <span>{attachmentLabel(file)}</span>
                    {file.spoiler ? (
                      <span>{t("attachment.spoiler")}</span>
                    ) : null}
                  </li>
                ))}
              </ul>
            ) : null}
            {failure === null ? null : (
              <p className="scheduled-error">
                {t("schedule.failed", { reason: reasonText(failure) })}
              </p>
            )}
            {error ? (
              <p role="alert" className="scheduled-error">
                {error}
              </p>
            ) : null}
          </div>
          {editing ? null : (
            <div className="lr-small-row__actions">
              {message.channel_id ? (
                <IconButton
                  size="xs"
                  label={t("schedule.sendNow")}
                  icon={<SendIcon size={14} />}
                  disabled={busy !== null}
                  onClick={() => void send()}
                />
              ) : null}
              <IconButton
                size="xs"
                label={t("row.edit")}
                icon={<PencilIcon size={14} />}
                disabled={busy !== null || !canEdit}
                onClick={() => onEditing(true)}
              />
              <IconButton
                size="xs"
                label={t("schedule.move")}
                icon={<ClockIcon size={14} />}
                disabled={busy !== null}
                onClick={() => setMoving(true)}
              />
              <IconButton
                size="xs"
                label={tc("delete")}
                icon={<TrashIcon size={14} />}
                disabled={busy !== null}
                onClick={() => void remove()}
              />
            </div>
          )}
          <TimeDialog
            open={moving}
            onClose={() => setMoving(false)}
            title={t("schedule.moveTitle")}
            confirmLabel={t("schedule.move")}
            current={message.send_at}
            onConfirm={(at) =>
              void run("move", () =>
                updateScheduled(id, { send_at: at.toISOString() }),
              )
            }
          />
        </article>
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}

/** Names the mentions as the conversation does, as far as it is known here. */
function useRowMentions(message: Scheduled, detail: ServerDetail | undefined) {
  const me = useUserId();
  const self = useSession((state) => state.user);
  const { target, channel_id } = message;
  const peer = target.kind === "dm" ? target.peer : null;
  // Who sees a post is its forum's.
  const forum = target.kind === "channel" ? target.forum_id : null;
  const inPost = Boolean(forum);
  const place = forum ?? channel_id;
  return useMemo(() => {
    if (detail) {
      const channel = detail.channels.find((row) => row.id === place);
      return {
        members: mentionMembers(detail.members),
        mentionable: mentionMembers(
          channel
            ? membersWhoSee(detail, channel)
            : inPost
              ? []
              : detail.members,
        ),
        roles: mentionRoles(detail),
        channels: channelOptions(detail),
        me,
        keywords: can(detail, "mention_everyone"),
      };
    }
    const members = [
      ...(peer && !peer.deleted
        ? [{ id: peer.id, name: peer.name, avatar_url: peer.avatar_url }]
        : []),
      ...(self ? [{ id: self.id, name: self.name }] : []),
    ];
    return {
      members,
      mentionable: members,
      roles: [],
      channels: [],
      me,
      keywords: false,
    };
  }, [detail, inPost, place, peer, self, me]);
}

function Text({ content }: { content: string }) {
  const renderMention = useMentionRenderer({ content });
  return (
    <div className="lr-small-row__text">
      <MessageContent
        content={content}
        renderMention={renderMention}
        interactive={false}
      />
    </div>
  );
}

/** Where it goes, as a link while the account can still go there. */
function Target({
  message: { target, channel_id },
  detail,
}: {
  message: Scheduled;
  detail: ServerDetail | undefined;
}) {
  const t = useT(chat);
  // A post's title waits for the forum's content notice (GEL-264).
  const inServer = target.kind === "channel" ? target : null;
  const hidden = useContentHidden(
    inServer?.server_id ?? null,
    inServer?.forum_id ?? null,
  );
  if (target.kind === "dm") {
    if (!target.peer)
      return <span className="scheduled-target">{t("schedule.goneDm")}</span>;
    const name = `@${personName(target.peer)}`;
    return channel_id ? (
      <Link
        to="/d/$channelId"
        params={{ channelId: channel_id }}
        className="scheduled-target"
        onClick={closeScheduled}
      >
        {name}
      </Link>
    ) : (
      <span className="scheduled-target">{name}</span>
    );
  }
  if (target.kind === "group") {
    const name = target.name || t("schedule.group");
    return channel_id ? (
      <Link
        to="/d/$channelId"
        params={{ channelId: channel_id }}
        className="scheduled-target"
        onClick={closeScheduled}
      >
        {name}
      </Link>
    ) : (
      <span className="scheduled-target">{name}</span>
    );
  }
  const channel = target.forum_name
    ? postName(target.forum_name, hidden ? "" : target.channel_name)
    : `#${starterName(target.channel_name, target.channel_starter_key)}`;
  const name = `${channel}, ${target.server_name}`;
  const voice = detail?.channels.some(
    (channel) => channel.id === channel_id && channel.kind === "voice",
  );
  return channel_id && target.server_id ? (
    <Link
      to="/s/$serverId/c/$channelId"
      params={{ serverId: target.server_id, channelId: channel_id }}
      // A voice channel's messages are in the chat beside its stage.
      hash={voice ? VOICE_CHAT_FRAGMENT : undefined}
      className="scheduled-target"
      onClick={closeScheduled}
    >
      {name}
    </Link>
  ) : (
    <span className="scheduled-target">{name}</span>
  );
}
