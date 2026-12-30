// "Deine Anfragen" (GEL-150): the requests to join a server that wait, and
// those declined until a new one is possible. A place of its own: a request
// outlives the server's listing and the directory.

import { Link } from "@tanstack/react-router";
import { useId, type CSSProperties } from "react";

import { LoadError } from "../components/LoadError.tsx";
import { ServerIconFace } from "../components/ServerIcon.tsx";
import { tileInitials, tileTint } from "../components/initials.ts";
import { notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { EmptyPage } from "../components/ui/EmptyPage.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import {
  useDirectoryStatus,
  useOwnJoinRequests,
  useWithdrawRequest,
} from "../discover/queries.ts";
import type { OwnJoinRequest } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { formatDate } from "../i18n/format.ts";
import "./discover.css";

export function OwnRequestsPage() {
  const t = useT(discovery);
  const { data: requests, isError, isFetching, refetch } = useOwnJoinRequests();
  const { data: directory } = useDirectoryStatus();
  return (
    <div className="discover-screen">
      <header className="page-header-line discover-head">
        <h1 id="own-requests-title">{t("own.title")}</h1>
      </header>
      <div className="discover-scroll">
        <section className="discover-page" aria-labelledby="own-requests-title">
          {!requests ? (
            isError ? (
              <LoadError
                message={t("own.loadFailed")}
                pending={isFetching}
                onRetry={() => void refetch()}
              />
            ) : (
              <SkeletonRows count={2} className="discover-skeleton" />
            )
          ) : requests.length === 0 ? (
            <EmptyPage title={t("own.empty")}>
              {directory?.enabled ? (
                <Link
                  to="/discover"
                  className={buttonClass({ variant: "primary" })}
                >
                  {t("own.emptyDiscover")}
                </Link>
              ) : null}
            </EmptyPage>
          ) : (
            <ul className="discover-list" aria-label={t("own.listLabel")}>
              {requests.map((request) => (
                <OwnRequestRow key={request.server_id} request={request} />
              ))}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}

function OwnRequestRow({ request }: { request: OwnJoinRequest }) {
  const t = useT(discovery);
  const nameId = useId();
  const withdraw = useWithdrawRequest();
  return (
    <li className="discover-row">
      <span
        aria-hidden="true"
        className="discover-tile"
        style={
          { "--server-tile": tileTint(request.server_id) } as CSSProperties
        }
      >
        <ServerIconFace
          url={request.icon_url}
          fallback={tileInitials(request.name)}
        />
      </span>
      <div className="discover-row-text">
        <h2 id={nameId}>{request.name}</h2>
        {request.state === "declined" ? (
          <p className="discover-row-description">
            {t("actions.declined")}
            {request.retry_at
              ? `. ${t("actions.declinedUntil", { date: formatDate(request.retry_at) })}`
              : null}
          </p>
        ) : null}
        <p className="discover-row-meta">
          {t("own.requestedOn", { date: formatDate(request.created_at) })}
        </p>
      </div>
      {request.state === "pending" ? (
        <Button
          className="discover-action"
          aria-describedby={nameId}
          pending={withdraw.isPending}
          pendingLabel={t("own.withdraw")}
          onClick={() =>
            withdraw.mutate(request.server_id, {
              onError: (error) => notifyError(error),
            })
          }
        >
          {t("own.withdraw")}
        </Button>
      ) : null}
    </li>
  );
}
