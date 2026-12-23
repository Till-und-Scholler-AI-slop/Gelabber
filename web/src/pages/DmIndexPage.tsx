// `/d`: no conversation picked yet. The overview stays: whoever opens it
// (the sidebar heading, a link, the back button) wants it, not the last DM,
// which the rail's tile opens itself (GEL-265). It offers to start a
// conversation or to add a friend.

import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { DmRow, FriendNav } from "../components/DmSidebar.tsx";
import { PlusIcon } from "../components/Icons.tsx";
import { NewMessageDialog } from "../components/NewMessageDialog.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { NAVIGATION_DRAWER_MAX_WIDTH } from "../components/WorkspaceNavigation.tsx";
import { lastDmId, useLastDm } from "../dms/lastDm.ts";
import { isGoneError, lastDmStillListed } from "../dms/open.ts";
import { forgetDm, useDm, useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { listSettled } from "../saved/copy.ts";
import { dms as dmsCatalog } from "../i18n/catalogs/dms.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { OperatorConversationEntry } from "../operatorMessages/OperatorConversation.tsx";

export function DmIndexPage() {
  const t = useT(dmsCatalog);
  const tf = useT(friendsCatalog);
  const client = useQueryClient();
  const userId = useUserId();
  const list = useDms();
  const { data: dms, isError, isFetching, refetch } = list;
  const settled = listSettled(list);
  const byUser = useLastDm((s) => s.byUser);
  const lastId = lastDmId(byUser, userId);
  const forgetLast = useLastDm((s) => s.forget);
  // Read-only: do not refetch last-DM from the index. A failed detail
  // says it is gone, so the rail stops opening it.
  const lastDetail = useDm(lastId ?? undefined, false);
  const detailFailed = Boolean(lastId && lastDetail.isError);
  // Where the sidebar sits in a closed drawer, this page lists the DMs. Only
  // there: each row subscribes to presence and unread state of its own.
  const drawer = useMediaQuery(`(max-width: ${NAVIGATION_DRAWER_MAX_WIDTH}px)`);
  const [writing, setWriting] = useState(false);

  useEffect(() => {
    if (!lastId) return;
    if (detailFailed && isGoneError(lastDetail.error)) {
      forgetDm(client, userId, lastId, { keepDetail: true });
      forgetLast(userId, lastId);
      return;
    }
    if (dms && settled && !lastDmStillListed(lastId, dms)) {
      forgetLast(userId, lastId);
    }
  }, [
    lastId,
    dms,
    settled,
    detailFailed,
    lastDetail.error,
    client,
    forgetLast,
    userId,
  ]);

  if (!settled && !dms?.length) return <MainSkeleton kind="list" />;
  if (isError)
    return (
      <div className="p-6">
        <LoadError
          message={t("index.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );

  const start = (
    <>
      <Button
        icon={<PlusIcon size={16} />}
        variant={dms && dms.length > 0 ? "secondary" : "primary"}
        onClick={() => setWriting(true)}
      >
        {t("newMessage")}
      </Button>
      <NewMessageDialog open={writing} onClose={() => setWriting(false)} />
    </>
  );

  if (dms && dms.length > 0)
    return (
      <div className="dm-index">
        {drawer ? (
          <div className="dm-index-list">
            <div className="dm-index-list-heading">
              <h1>{t("sidebar.title")}</h1>
              {start}
            </div>
            <FriendNav />
            <OperatorConversationEntry />
            <nav aria-label={t("list.label")} className="dm-index-rows">
              {dms.map((dm) => (
                <DmRow key={dm.id} dm={dm} active={false} />
              ))}
            </nav>
          </div>
        ) : (
          <div className="dm-index-hint">
            <p>{t("index.pick")}</p>
            {start}
          </div>
        )}
      </div>
    );

  // "Anfragen" is reached from here on a phone even without conversations.
  return (
    <div className="dm-index">
      {drawer ? (
        <>
          <FriendNav />
          <OperatorConversationEntry />
        </>
      ) : null}
      <div className="dm-index-hint">
        <h1>{t("index.empty")}</h1>
        <p>{t("index.emptyHint")}</p>
        <div className="dm-index-actions">
          {start}
          <Link
            to="/d/friends"
            search={{ tab: "add" }}
            className={buttonClass()}
          >
            {tf("add.open")}
          </Link>
        </div>
      </div>
    </div>
  );
}
