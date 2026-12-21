// `/d/requests` (#563): message requests from people on the user's servers.
// Each row shows what there is to decide on (GEL-318): the start of the
// first message, its time and the servers both are on. The whole row opens
// the conversation, with "Annehmen" / "Ablehnen" in place of the composer.

import { BlockButton } from "../blocks/BlockButton.tsx";
import { Link, useNavigate } from "@tanstack/react-router";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { LoadError } from "../components/LoadError.tsx";
import { formatFull } from "../components/messageTime.ts";
import { Avatar } from "../components/Avatar.tsx";
import { personName } from "../components/personName.ts";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { lastMessageTime, previewLine } from "../dms/preview.ts";
import type { MessageRequest } from "../dms/types.ts";
import { useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { formatList } from "../i18n/format.ts";
import {
  useAcceptDmRequest,
  useDeclineDmRequest,
  useDmRequests,
} from "./queries.ts";
import "./friends.css";

export function RequestsPage() {
  const t = useT(friendsCatalog);
  const { data, isPending, isError, isFetching, refetch } = useDmRequests();
  return (
    <div className="friends-page">
      <header className="friends-page__header">
        <h1>{t("requests.title")}</h1>
      </header>
      <div className="friends-page__body">
        <p className="friends-hint">{t("requests.hint")}</p>
        {isPending && !isError ? (
          <MainSkeleton kind="list" />
        ) : isError || !data ? (
          <LoadError
            message={t("requests.loadFailed")}
            pending={isFetching}
            onRetry={() => void refetch()}
          />
        ) : data.length === 0 ? (
          <p className="friends-empty">{t("requests.empty")}</p>
        ) : (
          <ul className="friend-list" aria-label={t("requests.title")}>
            {data.map((request) => (
              <RequestRow key={request.id} request={request} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function RequestRow({ request }: { request: MessageRequest }) {
  const t = useT(friendsCatalog);
  const navigate = useNavigate();
  const accept = useAcceptDmRequest();
  const decline = useDeclineDmRequest();
  const viewer = {
    id: useUserId(),
    name: useSession((state) => state.user?.name) ?? "",
  };
  const name = personName(request.peer);
  const first = request.first_message;
  const text = first ? previewLine(request, first, viewer) : "";
  // "über Atelier, Club und 2 weitere": the servers both are on.
  const servers = (request.shared_servers ?? []).map((server) => server.name);
  const more = (request.shared_server_count ?? servers.length) - servers.length;
  const via =
    servers.length > 0
      ? t("requests.via", {
          servers: formatList(
            more > 0
              ? [...servers, t("requests.moreServers", { count: more })]
              : servers,
          ),
        })
      : null;
  return (
    <li className="friend-row request-row">
      <Avatar
        id={request.peer.id}
        name={name}
        url={request.peer.avatar_url}
        decorative
      />
      <span className="friend-row__name">
        <span className="request-row__heading">
          <span>{name}</span>
          {first ? (
            <time
              className="request-row__time"
              dateTime={first.created_at}
              title={formatFull(first.created_at)}
            >
              {lastMessageTime(first.created_at)}
            </time>
          ) : null}
        </span>
        {text ? <span className="request-row__text">{text}</span> : null}
        {via ? <span className="friend-row__detail">{via}</span> : null}
      </span>
      <span className="friend-row__actions">
        {/* Its area covers the row: a click anywhere opens the request. */}
        <Link
          className={buttonClass({
            size: "sm",
            className: "request-row__open",
          })}
          to="/d/$channelId"
          params={{ channelId: request.id }}
          aria-label={`${t("requests.open")}: ${name}`}
        >
          {t("requests.open")}
        </Link>
        <Button
          size="sm"
          variant="primary"
          disabled={accept.isPending}
          onClick={() =>
            accept.mutate(request.id, {
              onSuccess: () =>
                void navigate({
                  to: "/d/$channelId",
                  params: { channelId: request.id },
                }),
            })
          }
        >
          {t("action.accept")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={decline.isPending}
          onClick={() => decline.mutate(request.id)}
        >
          {t("action.decline")}
        </Button>
      </span>
    </li>
  );
}

/**
 * In a conversation that is a message request: the answer bar for the
 * recipient, or the sender's note on what may still go. Declining leaves
 * the conversation for the list (GEL-318).
 */
export function RequestBar({
  channelId,
  peerId,
  peerName,
  incoming,
  remaining,
}: {
  channelId: string;
  peerId: string;
  peerName: string;
  incoming: boolean;
  remaining: number;
}) {
  const t = useT(friendsCatalog);
  const navigate = useNavigate();
  const accept = useAcceptDmRequest();
  const decline = useDeclineDmRequest();
  if (!incoming)
    return (
      <p className="request-bar request-bar--note" role="status">
        {t("bar.outgoing", { name: peerName, count: remaining })}
      </p>
    );
  return (
    <div className="request-bar" role="group" aria-label={t("requests.title")}>
      <p>{t("bar.incoming", { name: peerName })}</p>
      <div className="request-bar__actions">
        <Button
          variant="primary"
          disabled={accept.isPending}
          onClick={() => accept.mutate(channelId)}
        >
          {t("action.accept")}
        </Button>
        <Button
          variant="ghost"
          disabled={decline.isPending}
          onClick={() =>
            decline.mutate(channelId, {
              onSuccess: () => {
                notify(t("requests.declined"));
                void navigate({ to: "/d/requests" });
              },
            })
          }
        >
          {t("action.decline")}
        </Button>
        <BlockButton userId={peerId} name={peerName} />
      </div>
    </div>
  );
}
