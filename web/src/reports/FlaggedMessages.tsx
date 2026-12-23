// The server settings section "Gemeldete Nachrichten" (GEL-136): the open
// flags, oldest first, for the server's flag moderators. Each shows the
// message as it was when flagged, who flagged it and why, and is marked
// done; with `manage_messages` the message can be deleted on the way.

import { useNavigate } from "@tanstack/react-router";
import { useId, useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import { confirmAction } from "../components/confirm.ts";
import { LoadError } from "../components/LoadError.tsx";
import { isPlainClick } from "../components/plainClick.ts";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { postName } from "../forums/postName.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { formatFromNow } from "../i18n/format.ts";
import { mentionRoles, readableMentions } from "../messages/mentions.ts";
import { conversationPath } from "../operator/format.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { can } from "../servers/permissions.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useFlags, useSettleFlag } from "./queries.ts";
import type { Flag } from "./types.ts";
import "./reports.css";

export function FlaggedMessages({ server }: { server: ServerDetail }) {
  const t = useT(reports);
  const tc = useT(common);
  const listId = useId();
  const { data, isPending, error, isFetching, refetch } = useFlags(server.id);
  const settle = useSettleFlag(server.id);
  const status = useInlineStatus();
  // When the section opened: "vor 2 Stunden" needs no live clock.
  const [now] = useState(Date.now);
  const mayDelete = can(server, "manage_messages");
  const members = server.members.map((member) => ({
    id: member.user_id,
    name: member.name,
  }));
  const roles = mentionRoles(server);
  const channels = useKnownChannels();

  const run = (flag: Flag, remove: boolean) => {
    status.clear();
    settle.mutate(
      { flag, remove },
      {
        onError: (failure) =>
          status.show({
            tone: "error",
            message:
              failure instanceof ApiError
                ? apiErrorMessage(failure)
                : tc("notSaved"),
          }),
      },
    );
  };
  const remove = async (flag: Flag) => {
    const ok = await confirmAction({
      title: translate(chat, "delete.titleOther", {
        name: flag.snapshot.author.name,
      }),
      message: translate(chat, "delete.message"),
      confirmLabel: tc("delete"),
    });
    if (ok) run(flag, true);
  };
  const busy = (flag: Flag, remove: boolean) =>
    settle.isPending &&
    settle.variables?.flag.id === flag.id &&
    settle.variables.remove === remove;

  if (isPending) return <p className="settings-hint">{t("flags.loading")}</p>;
  if (error)
    return (
      <LoadError
        message={t("flags.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    );
  if (data.flags.length === 0)
    return <p className="settings-hint">{t("flags.empty")}</p>;
  return (
    <>
      <InlineStatus status={status.status} />
      <ul className="server-settings-list flag-list">
        {data.flags.map((flag) => {
          const labelId = `${listId}-${flag.id}`;
          const { snapshot } = flag;
          const { channel } = snapshot;
          return (
            <li key={flag.id} className="flag-row">
              <p id={labelId} className="flag-row__meta">
                {flag.reporter
                  ? t("flags.by", { name: flag.reporter.name })
                  : t("flags.byUnnamed")}
                {" · "}
                {t(`reasons.${flag.reason}`)}
                {" · "}
                <time dateTime={flag.created_at}>
                  {formatFromNow(
                    Math.min(Date.parse(flag.created_at), now),
                    now,
                  )}
                </time>
              </p>
              {flag.details ? (
                <p className="flag-row__details">{flag.details}</p>
              ) : null}
              <figure className="report-quote">
                <figcaption>
                  {snapshot.author.name}
                  {channel.forum_name !== undefined
                    ? ` · ${postName(channel.forum_name, channel.name ?? "")}`
                    : channel.name
                      ? ` · #${channel.name}`
                      : ""}
                </figcaption>
                {snapshot.content ? (
                  <blockquote>
                    {readableMentions(
                      snapshot.content,
                      members,
                      roles,
                      channels,
                      server.emoji,
                    )}
                  </blockquote>
                ) : null}
                {snapshot.attachments.length > 0 ? (
                  <p className="report-quote__files">
                    {snapshot.attachments.join(", ")}
                  </p>
                ) : null}
              </figure>
              <div className="flag-row__actions">
                {flag.message_exists ? (
                  <MessageLink flag={flag} />
                ) : (
                  <span className="flag-row__gone">{t("flags.deleted")}</span>
                )}
                <Button
                  size="sm"
                  aria-describedby={labelId}
                  disabled={settle.isPending}
                  pending={busy(flag, false)}
                  pendingLabel={t("flags.done")}
                  onClick={() => run(flag, false)}
                >
                  {t("flags.done")}
                </Button>
                {mayDelete && flag.message_exists ? (
                  <Button
                    size="sm"
                    variant="danger-outline"
                    aria-describedby={labelId}
                    disabled={settle.isPending}
                    pending={busy(flag, true)}
                    pendingLabel={t("flags.delete")}
                    onClick={() => void remove(flag)}
                  >
                    {t("flags.delete")}
                  </Button>
                ) : null}
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}

/** "Zur Nachricht": the message in its channel, as a link opens it. */
function MessageLink({ flag }: { flag: Flag }) {
  const t = useT(reports);
  const navigate = useNavigate();
  const path = conversationPath(flag.snapshot);
  return (
    <a
      className="flag-row__open"
      href={path}
      onClick={(event) => {
        if (!isPlainClick(event)) return;
        event.preventDefault();
        void navigate({ href: path });
      }}
    >
      {t("flags.open")}
    </a>
  );
}
