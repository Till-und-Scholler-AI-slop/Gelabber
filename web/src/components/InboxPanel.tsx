// The inbox (GEL-221): the account's recent mentions and its unread
// conversations across every server and the direct messages, each a way
// into the conversation. Opened from the rail, with Strg/⌘+I and from the
// overview's "{n} weitere Kanäle" (inboxView.ts).

import { BotLabel } from "./BotLabel.tsx";
import { NO_SERVER_EMOJI, ServerEmojiContext } from "./serverEmojiContext.ts";
import { Link } from "@tanstack/react-router";
import { useEffect, useId, useMemo, useRef } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { useDms } from "../dms/queries.ts";
import { useConversationName } from "../dms/group.ts";
import type { Conversation } from "../dms/types.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useContentHidden } from "../messages/hiddenContent.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { mentionRoles, type MentionMember } from "../messages/mentions.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { messagePreview, VOICE_CHAT_FRAGMENT } from "../messages/notify.ts";
import { useMentions } from "../messages/queries.ts";
import { useMarkManyRead, useReadState } from "../messages/readState.ts";
import { ModeratesHere } from "../messages/spoilers.ts";
import { plainLine } from "../messages/system.ts";
import type { Mention } from "../messages/types.ts";
import { can } from "../servers/permissions.ts";
import { useServerDetails, useServers } from "../servers/queries.ts";
import { starterName } from "../servers/starterNames.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Avatar } from "./Avatar.tsx";
import { confirmWithUndo, useMarkEverythingRead } from "./confirmedActions.ts";
import { CheckCheckIcon, CheckIcon, CloseIcon } from "./Icons.tsx";
import {
  closeInbox,
  showInbox,
  useInboxView,
  type InboxView,
} from "./inboxView.ts";
import {
  unreadGroups,
  unreadServers,
  type UnreadEntry,
} from "./inboxUnread.ts";
import { mentionRenderer, messagePing } from "./mentionRenderer.tsx";
import { personName } from "./personName.ts";
import { formatFull, formatWhen } from "./messageTime.ts";
import { Modal } from "./Modal.tsx";
import { shellShortcut } from "./shellShortcuts.ts";
import { notifyError } from "./toasts.ts";
import { nextChipIndex } from "./ui/chipKeys.ts";
import "./inbox.css";
import { ChannelIcon } from "./ChannelIcon.tsx";
import { postName } from "../forums/postName.ts";

export function InboxPanel() {
  const t = useT(shell);
  const view = useInboxView((state) => state.view);
  const opened = useInboxView((state) => state.opened);
  return (
    <Modal
      open={view !== null}
      onClose={closeInbox}
      title={t("inbox.title")}
      large
    >
      {/* Mounted anew each time it opens: the mentions are asked for again. */}
      {view ? <InboxBody key={opened} view={view} /> : null}
    </Modal>
  );
}

const TABS = ["mentions", "unread"] as const;

function InboxBody({ view }: { view: NonNullable<InboxView> }) {
  const t = useT(shell);
  const id = useId();
  // Strg/⌘+I closes it again. The workspace's shortcuts rest while a
  // dialog is open; marked handled, this one does not reach them.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.repeat || shellShortcut(event)?.kind !== "inbox") return;
      event.preventDefault();
      closeInbox();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const pick = (tab: (typeof TABS)[number]) => {
    if (tab === view.tab) return;
    showInbox(tab === "mentions" ? { tab } : { tab, serverId: null });
  };
  return (
    <div className="inbox">
      <div role="tablist" aria-label={t("inbox.title")} className="inbox-tabs">
        {TABS.map((tab, index) => (
          <button
            key={tab}
            type="button"
            role="tab"
            id={`${id}-${tab}`}
            aria-controls={`${id}-panel`}
            aria-selected={view.tab === tab}
            tabIndex={view.tab === tab ? 0 : -1}
            className="inbox-tab"
            onClick={() => pick(tab)}
            onKeyDown={(event) => {
              const next = nextChipIndex(
                event.key,
                index,
                TABS.map(() => false),
              );
              if (next === null) return;
              event.preventDefault();
              pick(TABS[next]!);
              const sibling = event.currentTarget.parentElement?.children[next];
              if (sibling instanceof HTMLElement) sibling.focus();
            }}
          >
            {t(tab === "mentions" ? "inbox.mentions" : "inbox.unread")}
          </button>
        ))}
      </div>
      <div
        role="tabpanel"
        id={`${id}-panel`}
        aria-labelledby={`${id}-${view.tab}`}
        className="inbox-panel"
      >
        {view.tab === "mentions" ? (
          <Mentions />
        ) : (
          <Unread serverId={view.serverId} />
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Erwähnungen

function Mentions() {
  const t = useT(shell);
  const tCommon = useT(common);
  const query = useMentions(true);
  const blocked = useBlockedIds();
  const { data: dms } = useDms();
  const mentions = (query.data?.pages ?? [])
    .flatMap((page) => page.mentions)
    // The server leaves them out; this keeps to a block made just now.
    .filter((mention) => !blocked.has(mention.message.author.id));
  // Their members and roles name the mentions in the text.
  const details = useServerDetails([
    ...new Set(
      mentions.flatMap((mention) =>
        mention.server_id ? [mention.server_id] : [],
      ),
    ),
  ]);
  const more = useRef<HTMLDivElement>(null);
  const {
    hasNextPage,
    isFetchingNextPage,
    isFetchNextPageError,
    fetchNextPage,
  } = query;
  const readsOn = hasNextPage && !isFetchingNextPage && !isFetchNextPageError;
  // The next page once the end of the list comes into view; after a failed
  // one only the button reads on.
  useEffect(() => {
    const end = more.current;
    if (!end || !readsOn) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) void fetchNextPage();
    });
    observer.observe(end);
    return () => observer.disconnect();
  }, [readsOn, fetchNextPage, mentions.length]);

  if (query.isPending)
    return <p className="inbox-note">{tCommon("loading")}</p>;
  const failed = (
    <div className="inbox-note" role="alert">
      <p>{t("inbox.mentionsFailed")}</p>
      <button
        type="button"
        className="inbox-retry"
        onClick={() =>
          void (isFetchNextPageError ? fetchNextPage() : query.refetch())
        }
      >
        {tCommon("tryAgain")}
      </button>
    </div>
  );
  if (query.isError && mentions.length === 0) return failed;
  return (
    <>
      {mentions.length === 0 && !hasNextPage ? (
        <p className="inbox-note">{t("inbox.mentionsEmpty")}</p>
      ) : (
        <ul className="inbox-list">
          {mentions.map((mention) => (
            <li key={mention.message.id}>
              <MentionRow
                mention={mention}
                detail={details.find((row) => row.id === mention.server_id)}
                dms={dms ?? []}
              />
            </li>
          ))}
        </ul>
      )}
      {isFetchNextPageError ? (
        failed
      ) : hasNextPage ? (
        <div ref={more} className="inbox-note" aria-hidden="true">
          {tCommon("loading")}
        </div>
      ) : null}
    </>
  );
}

function MentionRow({
  mention,
  detail,
  dms,
}: {
  mention: Mention;
  detail: ServerDetail | undefined;
  dms: readonly Conversation[];
}) {
  const t = useT(shell);
  const ts = useT(serverTexts);
  const me = useUserId();
  const self = useSession((state) => state.user);
  const nameOf = useConversationName();
  const { message } = mention;
  const hidden = useContentHidden(
    mention.server_id,
    mention.forum_id ?? message.channel_id,
  );
  const dm =
    mention.server_id === null
      ? dms.find((row) => row.id === message.channel_id)
      : undefined;
  const renderMention = useMemo(() => {
    const members: MentionMember[] = detail
      ? detail.members.map((member) => ({
          id: member.user_id,
          name: member.name,
        }))
      : [
          ...(self ? [{ id: self.id, name: self.name }] : []),
          ...(dm?.kind === "dm"
            ? [{ id: dm.peer.id, name: dm.peer.name }]
            : []),
          ...(dm?.kind === "group"
            ? dm.members
                .filter((member) => member.id !== self?.id)
                .map((member) => ({ id: member.id, name: member.name }))
            : []),
          { id: message.author.id, name: message.author.name },
        ];
    return mentionRenderer(
      members,
      detail ? mentionRoles(detail) : [],
      me,
      message.content,
      messagePing(message),
    );
  }, [detail, self, dm, me, message]);
  const where =
    mention.server_id === null ? (
      <span className="inbox-where">
        <span className="inbox-where__place">
          {dm ? nameOf(dm) : personName(message.author)}
        </span>
        <span className="inbox-where__detail">{t("rail.dms")}</span>
      </span>
    ) : (
      <span className="inbox-where">
        <span className="inbox-where__place">
          <ChannelIcon
            kind={
              mention.channel_kind === "voice"
                ? "voice"
                : mention.channel_kind === "post"
                  ? "forum"
                  : "text"
            }
            size={14}
          />
          {mention.forum_name
            ? postName(
                mention.forum_name,
                hidden ? "" : (mention.channel_name ?? ""),
              )
            : starterName(
                mention.channel_name ?? "",
                mention.channel_starter_key,
              )}
        </span>
        <span className="inbox-where__detail">
          {mention.server_name ?? detail?.name ?? ""}
        </span>
      </span>
    );
  const body = hidden ? (
    <>
      {where}
      <span className="inbox-mention__text">{ts("contentNotice.hidden")}</span>
    </>
  ) : (
    <>
      {where}
      <span className="inbox-mention__message">
        <Avatar
          id={message.author.id}
          name={message.author.name}
          url={message.author.avatar_url}
          decorative
        />
        <span className="inbox-mention__body">
          <span className="inbox-mention__top">
            <span className="inbox-mention__author">
              {personName(message.author)}
              <BotLabel of={message.author} />
            </span>
            <time
              dateTime={message.created_at}
              title={formatFull(message.created_at)}
            >
              {formatWhen(message.created_at)}
            </time>
          </span>
          <span className="inbox-mention__text">
            {plainLine(message) ??
              (message.content ? (
                <ModeratesHere.Provider
                  value={Boolean(detail && can(detail, "manage_messages"))}
                >
                  <ServerEmojiContext.Provider
                    value={detail?.emoji ?? NO_SERVER_EMOJI}
                  >
                    <MessageContent
                      content={message.content}
                      renderMention={renderMention}
                      interactive={false}
                    />
                  </ServerEmojiContext.Provider>
                </ModeratesHere.Provider>
              ) : (
                messagePreview(message, "")
              ))}
          </span>
        </span>
      </span>
    </>
  );
  return mention.server_id === null ? (
    <Link
      to="/d/$channelId"
      params={{ channelId: message.channel_id }}
      search={{ m: message.id }}
      className="inbox-mention"
      onClick={closeInbox}
    >
      {body}
    </Link>
  ) : (
    <Link
      to="/s/$serverId/c/$channelId"
      params={{ serverId: mention.server_id, channelId: message.channel_id }}
      search={{ m: message.id }}
      // A voice channel's message opens its chat, beside the stage.
      hash={mention.channel_kind === "voice" ? VOICE_CHAT_FRAGMENT : undefined}
      className="inbox-mention"
      onClick={closeInbox}
    >
      {body}
    </Link>
  );
}

// ---------------------------------------------------------------------------
// Ungelesen

function Unread({ serverId }: { serverId: string | null }) {
  const t = useT(shell);
  const tNotifications = useT(notifications);
  const { data: rows } = useReadState();
  const { data: servers } = useServers();
  const { data: dms } = useDms();
  const now = useMuteClock();
  const ids = useMemo(() => unreadServers(rows ?? [], now), [rows, now]);
  const details = useServerDetails(ids);
  const groups = unreadGroups({
    rows: rows ?? [],
    servers: servers ?? [],
    details,
    dms: dms ?? [],
    serverId,
    now,
    viewer: useUserId(),
  });
  const markMany = useMarkManyRead();
  const everything = useMarkEverythingRead();
  const filter = serverId
    ? (servers ?? []).find((server) => server.id === serverId)
    : undefined;
  const failed = (error: unknown) =>
    notifyError(error, t("rowMenu.notMarkedRead"));
  const markAll = () => {
    if (serverId === null) {
      void everything.markRead().catch(failed);
      return;
    }
    // One server: its read positions go back with "Rückgängig", as
    // everything's do (read-restore).
    void markMany({ server: serverId })
      .then((undo) =>
        confirmWithUndo(
          tNotifications("done.markedRead", { name: filter?.name ?? "" }),
          undo,
        ),
      )
      .catch(failed);
  };
  const markOne = (entry: UnreadEntry) =>
    void markMany({ channel: entry.channelId })
      .then((undo) =>
        confirmWithUndo(
          tNotifications("done.markedRead", { name: entryName(entry) }),
          undo,
        ),
      )
      .catch(failed);
  return (
    <>
      <div className="inbox-bar">
        {serverId !== null ? (
          <span className="inbox-filter">
            <span className="inbox-filter__label">
              {t("inbox.only", { server: filter?.name ?? "" })}
            </span>
            <button
              type="button"
              className="inbox-filter__remove"
              aria-label={t("inbox.removeFilter")}
              title={t("inbox.removeFilter")}
              onClick={() => showInbox({ tab: "unread", serverId: null })}
            >
              <CloseIcon size={14} />
            </button>
          </span>
        ) : null}
        <button
          type="button"
          className="inbox-mark-all"
          disabled={groups.length === 0}
          onClick={markAll}
        >
          <CheckCheckIcon size={16} />
          {t("rowMenu.markEverythingRead")}
        </button>
      </div>
      {groups.length === 0 ? (
        <p className="inbox-note">{t("inbox.unreadEmpty")}</p>
      ) : (
        groups.map((group) => (
          <UnreadSection
            key={group.server?.id ?? "dms"}
            name={group.server?.name ?? t("rail.dms")}
            serverId={group.server?.id ?? null}
            entries={group.entries}
            onMarkRead={markOne}
          />
        ))
      )}
    </>
  );
}

function entryName(entry: UnreadEntry): string {
  return entry.kind === "text" ? `#${entry.name}` : entry.name;
}

function UnreadSection({
  name,
  serverId,
  entries,
  onMarkRead,
}: {
  name: string;
  serverId: string | null;
  entries: readonly UnreadEntry[];
  onMarkRead: (entry: UnreadEntry) => void;
}) {
  const t = useT(shell);
  const tServers = useT(serverTexts);
  const heading = useId();
  return (
    <section className="inbox-group" aria-labelledby={heading}>
      <h3 id={heading} className="inbox-group__name">
        {name}
      </h3>
      <ul className="inbox-list">
        {entries.map((entry) => {
          const inner = (
            <>
              <span className="inbox-unread__icon">
                {entry.kind === "dm" ? (
                  <Avatar
                    id={entry.peerId ?? null}
                    name={entry.name}
                    url={entry.avatar ?? null}
                    decorative
                  />
                ) : (
                  <ChannelIcon
                    kind={entry.kind === "post" ? "forum" : entry.kind}
                    size={16}
                  />
                )}
              </span>
              <span className="inbox-unread__name">{entry.name}</span>
              <span className="inbox-unread__count">
                {tServers("overview.new", { count: entry.unread })}
              </span>
              {entry.mentions > 0 ? (
                <span
                  className="inbox-unread__mentions"
                  role="img"
                  aria-label={t("rail.mentions", { count: entry.mentions })}
                >
                  @{entry.mentions}
                </span>
              ) : null}
            </>
          );
          return (
            <li key={entry.channelId} className="inbox-unread">
              {serverId === null ? (
                <Link
                  to="/d/$channelId"
                  params={{ channelId: entry.channelId }}
                  className="inbox-unread__open"
                  onClick={closeInbox}
                >
                  {inner}
                </Link>
              ) : (
                <Link
                  to="/s/$serverId/c/$channelId"
                  params={{ serverId, channelId: entry.channelId }}
                  hash={
                    entry.kind === "voice" ? VOICE_CHAT_FRAGMENT : undefined
                  }
                  className="inbox-unread__open"
                  onClick={closeInbox}
                >
                  {inner}
                </Link>
              )}
              <button
                type="button"
                className="inbox-unread__read"
                aria-label={t("inbox.markRead", { name: entryName(entry) })}
                title={t("rowMenu.markRead")}
                onClick={() => onMarkRead(entry)}
              >
                <CheckIcon size={15} />
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
