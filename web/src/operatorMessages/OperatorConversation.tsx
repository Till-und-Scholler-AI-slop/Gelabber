// The operators' conversation (GEL-191): its entry pinned above the direct
// messages and its page at `/d/operator`. The badge "Offiziell" and the
// shield exist only here; nothing a direct message renders can show them.

import { Link } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

import { useSession } from "../auth/store.ts";
import { ExternalIcon, ShieldIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Badge } from "../components/ui/Badge.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { formatDate } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { unreadLabel } from "../messages/notifyLevel.ts";
import { usePlaceTitle } from "../messages/unreadIndicators.ts";
import { silenceWhileViewing } from "../pwa/notifications.ts";
import {
  OPERATOR_CONVERSATION,
  OPERATOR_PATH,
  operatorContact,
  operatorTitle,
  type OperatorInbox,
} from "./inbox.ts";
import { useMarkOperatorMessagesRead, useOperatorInbox } from "./queries.ts";
import "./operatorMessages.css";

const WHEN: Intl.DateTimeFormatOptions = {
  dateStyle: "medium",
  timeStyle: "short",
};

/** "Offiziell": only the operators' conversation carries it. */
export function OfficialBadge() {
  const t = useT(dms);
  return <Badge tone="accent">{t("operator.official")}</Badge>;
}

function OperatorIcon() {
  return (
    <span className="operator-conversation-icon" aria-hidden="true">
      <ShieldIcon size={18} />
    </span>
  );
}

/**
 * The entry above the direct messages, once the account has an official
 * message; its unread ones counted as a direct message's.
 */
export function OperatorConversationEntry() {
  const { data } = useOperatorInbox();
  // unreadLabel speaks the interface's language: a switch redraws it.
  useCurrentLocale();
  if (!data || data.messages.length === 0) return null;
  const unread = Math.max(0, data.unread);
  return (
    <div className="operator-conversation-entry">
      <Link
        to={OPERATOR_PATH}
        className={["dm-row", unread > 0 ? "is-unread" : ""].join(" ")}
        activeProps={{
          className: "dm-row is-active",
          "aria-current": "page",
        }}
      >
        <OperatorIcon />
        <span className="dm-row-name">{operatorTitle(data.instance)}</span>
        <OfficialBadge />
        {unread > 0 ? (
          <Badge
            tone="count"
            className="unread-count"
            role="img"
            aria-label={unreadLabel({ count: unread, dot: false }) ?? undefined}
          >
            {unread > 99 ? "99+" : unread}
          </Badge>
        ) : null}
      </Link>
    </div>
  );
}

/** `/d/operator`: the official messages, oldest first, and no composer. */
export function OperatorConversationPage() {
  const t = useT(dms);
  const { data, isPending, isError, isFetching, refetch } = useOperatorInbox();
  usePlaceTitle(data ? operatorTitle(data.instance) : null);
  useSeen(data);
  if (isPending && !isError) return <MainSkeleton kind="chat" />;
  if (!data)
    return (
      <div className="p-6">
        <LoadError
          message={t("operator.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  const contact = operatorContact(data.contact);
  return (
    <div className="operator-conversation">
      <header className="operator-conversation__header">
        <OperatorIcon />
        <h1>{operatorTitle(data.instance)}</h1>
        <OfficialBadge />
      </header>
      <div className="operator-conversation__body">
        <p className="operator-conversation__note">{t("operator.note")}</p>
        {data.messages.length === 0 ? (
          <p className="operator-conversation__empty">{t("operator.empty")}</p>
        ) : (
          <ol
            className="operator-conversation__messages"
            aria-label={t("operator.messages")}
          >
            {data.messages.map((message) => (
              <li key={message.id} className="operator-message">
                <time dateTime={message.created_at}>
                  {formatDate(message.created_at, WHEN)}
                </time>
                <div className="lr-message-text">
                  <MessageContent content={message.content} />
                </div>
              </li>
            ))}
          </ol>
        )}
        {contact ? (
          <a
            className={buttonClass({ variant: "secondary" })}
            href={contact.href}
            {...(contact.kind === "web"
              ? { target: "_blank", rel: "noopener noreferrer" }
              : {})}
          >
            {contact.kind === "email"
              ? t("operator.replyByEmail")
              : t("operator.contact")}
            {contact.kind === "web" ? (
              <ExternalIcon size={14} aria-hidden="true" />
            ) : null}
          </a>
        ) : null}
      </div>
    </div>
  );
}

/**
 * While the page is in front its messages are read: unread ones are marked
 * read when it opens, as they arrive and when the window comes back, and no
 * window raises a notification for them meanwhile. When the server refuses,
 * it is asked again once the window comes back or another message arrives.
 */
function useSeen(inbox: OperatorInbox | undefined) {
  const me = useSession((state) => state.user?.id);
  const mark = useMarkOperatorMessagesRead();
  const unread = (inbox?.unread ?? 0) > 0;
  const newest = inbox?.messages.at(-1)?.id;
  const asked = useRef<string>(undefined);
  const { mutate, isPending, isError } = mark;
  useEffect(() => {
    if (me) return silenceWhileViewing(me, OPERATOR_CONVERSATION);
  }, [me]);
  useEffect(() => {
    if (!unread || isPending) return;
    const seen = () => {
      if (document.visibilityState !== "visible" || !document.hasFocus())
        return;
      asked.current = newest;
      mutate();
    };
    if (!isError || asked.current !== newest) seen();
    window.addEventListener("focus", seen);
    document.addEventListener("visibilitychange", seen);
    return () => {
      window.removeEventListener("focus", seen);
      document.removeEventListener("visibilitychange", seen);
    };
  }, [unread, newest, isPending, isError, mutate]);
}
