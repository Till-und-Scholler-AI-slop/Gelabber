// "Beitrittsanfragen" in the server settings: the requests that wait, which
// the owner and `moderate_members` answer, ask back about (GEL-146) or ban
// (GEL-121), and the history of the last 30 days.

import { useId, useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import { Avatar } from "../components/Avatar.tsx";
import { confirmAction } from "../components/confirm.ts";
import { LoadError } from "../components/LoadError.tsx";
import { BanDialog } from "../components/MemberActions.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { formatFull } from "../components/messageTime.ts";
import { Button } from "../components/ui/Button.tsx";
import { Strip } from "../components/ui/Strip.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import {
  useAnswerJoinRequest,
  useDeclineJoinRequests,
  useDropJoinRequest,
  useJoinHistory,
  useJoinRequests,
} from "../discover/queries.ts";
import type { JoinDecision, JoinRequest } from "../discover/types.ts";
import { useMessagePerson } from "../dms/useMessagePerson.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatFromNow } from "../i18n/format.ts";
import type { ServerDetail } from "../servers/types.ts";
import "./serverDirectory.css";

type View = "open" | "history";

type ListProps = {
  server: ServerDetail;
  /** The heading that names the list. */
  titleId: string;
};

/** With fewer, one by one is as quick. */
const DECLINE_ALL_FROM = 3;

export function JoinRequestQueue({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const [view, setView] = useState<View>("open");
  const titleId = useId();
  return (
    <div className="server-directory-requests">
      <div className="server-directory-requests__head">
        <h3 id={titleId}>{t("joinRequests.title")}</h3>
        <Strip<View>
          label={t("joinRequests.view")}
          options={[
            { value: "open", label: t("joinRequests.open") },
            { value: "history", label: t("joinRequests.history") },
          ]}
          value={view}
          onChange={setView}
        />
      </div>
      {view === "open" ? (
        <OpenRequests server={server} titleId={titleId} />
      ) : (
        <History server={server} titleId={titleId} />
      )}
    </div>
  );
}

/** "vor 2 Stunden", from when the list opened: it needs no live clock. What
 * came in since is clamped to it, never "in 5 Minuten". */
function Ago({ at, now }: { at: string; now: number }) {
  return (
    <time dateTime={at} title={formatFull(at)}>
      {formatFromNow(Math.min(Date.parse(at), now), now)}
    </time>
  );
}

/** The link a request came through (GEL-153). */
function ViaInvite({ invite }: Pick<JoinRequest, "invite">) {
  const t = useT(serverSettings);
  if (!invite) return null;
  return (
    <span className="server-directory-requests__via">
      {invite.by
        ? t("joinRequests.viaInviteFrom", { name: invite.by.name })
        : t("joinRequests.viaInvite")}
    </span>
  );
}

function OpenRequests({ server, titleId }: ListProps) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const {
    data: requests,
    isPending,
    error,
    isFetching,
    refetch,
  } = useJoinRequests(server.id);
  const answer = useAnswerJoinRequest(server.id);
  const declineAll = useDeclineJoinRequests(server.id);
  const dropRequest = useDropJoinRequest(server.id);
  const { message: ask } = useMessagePerson();
  const [banning, setBanning] = useState<JoinRequest | null>(null);
  // Kept while the profile closes, so it does not empty on the way out.
  const [profile, setProfile] = useState<JoinRequest | null>(null);
  const [profileOpen, setProfileOpen] = useState(false);
  const status = useInlineStatus();
  const [now] = useState(Date.now);
  const failed = (failure: Error) =>
    status.show({
      tone: "error",
      message:
        failure instanceof ApiError ? apiErrorMessage(failure) : tc("notSaved"),
    });
  const respond = (request: JoinRequest, accept: boolean) => {
    status.clear();
    answer.mutate({ userId: request.user_id, accept }, { onError: failed });
  };
  const respondAll = async (shown: readonly JoinRequest[]) => {
    status.clear();
    const confirmed = await confirmAction({
      title: t("joinRequests.declineAllTitle", { count: shown.length }),
      message: t("joinRequests.declineAllMessage"),
      confirmLabel: t("joinRequests.declineAll"),
      tone: "danger",
    });
    if (confirmed)
      declineAll.mutate(
        shown.map((request) => request.user_id),
        { onError: failed },
      );
  };
  const busy = answer.isPending || declineAll.isPending;
  const answering = (request: JoinRequest, accept: boolean) =>
    answer.isPending &&
    answer.variables?.userId === request.user_id &&
    answer.variables.accept === accept;

  let body;
  if (isPending)
    body = <p className="settings-hint">{t("joinRequests.loading")}</p>;
  else if (error)
    body = (
      <LoadError
        message={t("joinRequests.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    );
  else if (requests.length === 0)
    body = <p className="settings-hint">{t("joinRequests.empty")}</p>;
  else
    body = (
      <>
        <ul className="server-settings-list" aria-labelledby={titleId}>
          {requests.map((request) => {
            const nameId = `${titleId}-${request.user_id}`;
            return (
              <li key={request.user_id} className="server-settings-row">
                <button
                  type="button"
                  className="server-directory-requests__person"
                  aria-haspopup="dialog"
                  onClick={() => {
                    setProfile(request);
                    setProfileOpen(true);
                  }}
                >
                  <Avatar
                    id={request.user_id}
                    name={request.name}
                    url={request.avatar_url}
                    decorative
                  />
                  <span className="server-settings-row__main">
                    <span className="server-settings-row__name">
                      <span id={nameId}>{request.name}</span>
                      <span className="server-directory-requests__when">
                        <Ago at={request.created_at} now={now} />
                      </span>
                    </span>
                    <ViaInvite invite={request.invite} />
                    {request.message ? (
                      <span className="server-directory-requests__message">
                        {request.message}
                      </span>
                    ) : null}
                  </span>
                </button>
                <div className="server-settings-row__actions">
                  <Button
                    size="sm"
                    variant="primary"
                    aria-describedby={nameId}
                    disabled={busy}
                    pending={answering(request, true)}
                    pendingLabel={t("joinRequests.accept")}
                    onClick={() => respond(request, true)}
                  >
                    {t("joinRequests.accept")}
                  </Button>
                  <Button
                    size="sm"
                    aria-describedby={nameId}
                    disabled={busy}
                    pending={answering(request, false)}
                    pendingLabel={t("joinRequests.decline")}
                    onClick={() => respond(request, false)}
                  >
                    {t("joinRequests.decline")}
                  </Button>
                  <MoreButton
                    label={t("moreFor", { name: request.name })}
                    entries={[
                      {
                        kind: "item",
                        label: t("joinRequests.ask"),
                        icon: "pencil",
                        onSelect: () => ask(request.user_id),
                      },
                      {
                        kind: "item",
                        label: t("joinRequests.ban"),
                        icon: "close",
                        disabled: busy,
                        onSelect: () => setBanning(request),
                      },
                    ]}
                  />
                </div>
              </li>
            );
          })}
        </ul>
        {requests.length >= DECLINE_ALL_FROM ? (
          <div className="settings-actions">
            <Button
              size="sm"
              disabled={busy}
              pending={declineAll.isPending}
              pendingLabel={t("joinRequests.declineAll")}
              onClick={() => void respondAll(requests)}
            >
              {t("joinRequests.declineAll")}
            </Button>
          </div>
        ) : null}
      </>
    );

  return (
    <>
      <InlineStatus status={status.status} />
      {body}
      <BanDialog
        serverId={server.id}
        target={banning && { id: banning.user_id, name: banning.name }}
        onClose={() => setBanning(null)}
        onBanned={dropRequest}
      />
      {profile ? (
        <UserProfileDialog
          userId={profile.user_id}
          known={profile}
          open={profileOpen}
          onClose={() => setProfileOpen(false)}
        />
      ) : null}
    </>
  );
}

/** Who was let in or turned away in the last 30 days, and by whom. */
function History({ server, titleId }: ListProps) {
  const t = useT(serverSettings);
  const history = useJoinHistory(server.id);
  const [now] = useState(Date.now);
  const entries = history.data?.pages.flatMap((page) => page.entries) ?? [];
  if (history.isPending)
    return <p className="settings-hint">{t("joinRequests.historyLoading")}</p>;
  if (history.isError && !history.data)
    return (
      <LoadError
        message={t("joinRequests.historyFailed")}
        pending={history.isFetching}
        onRetry={() => void history.refetch()}
      />
    );
  if (entries.length === 0)
    return <p className="settings-hint">{t("joinRequests.historyEmpty")}</p>;
  return (
    <>
      <p className="settings-hint">{t("joinRequests.historyHint")}</p>
      <ul className="server-settings-list" aria-labelledby={titleId}>
        {entries.map((entry) => (
          <li key={entry.id} className="server-settings-row">
            <Avatar
              id={entry.user.id}
              name={entry.user.name}
              url={entry.user.avatar_url}
              decorative
            />
            <div className="server-settings-row__main">
              <span className="server-settings-row__name">
                {entry.user.name}
              </span>
              <span className="server-directory-requests__when">
                <Outcome entry={entry} />{" "}
                <Ago at={entry.decided_at} now={now} />
              </span>
            </div>
          </li>
        ))}
      </ul>
      {history.isFetchNextPageError ? (
        <LoadError
          message={t("joinRequests.historyMoreFailed")}
          pending={history.isFetchingNextPage}
          onRetry={() => void history.fetchNextPage()}
        />
      ) : history.hasNextPage ? (
        <div className="settings-actions">
          <Button
            size="sm"
            pending={history.isFetchingNextPage}
            pendingLabel={t("joinRequests.loadingMore")}
            onClick={() => void history.fetchNextPage()}
          >
            {t("joinRequests.more")}
          </Button>
        </div>
      ) : null}
    </>
  );
}

function Outcome({ entry }: { entry: JoinDecision }) {
  const t = useT(serverSettings);
  return entry.by
    ? t(
        entry.decision === "accepted"
          ? "joinRequests.acceptedBy"
          : "joinRequests.declinedBy",
        { name: entry.by.name },
      )
    : t(
        entry.decision === "accepted"
          ? "joinRequests.accepted"
          : "joinRequests.declined",
      );
}
