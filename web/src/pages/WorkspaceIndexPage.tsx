// `/`: reopen the server or DM the user was in last (else the first
// server), or welcome someone who has none yet.

import { Link } from "@tanstack/react-router";
import { useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { Redirect } from "../components/Redirect.tsx";
import {
  CreateServerDialog,
  JoinServerForm,
} from "../components/ServerDialogs.tsx";
import { Button } from "../components/ui/Button.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { useDms } from "../dms/queries.ts";
import { InstallDisclosure } from "../pwa/InstallApp.tsx";
import { installHintUseful, useInstallation } from "../pwa/install.ts";
import { listSettled } from "../saved/copy.ts";
import { startPlace, useLastPlace } from "../servers/lastPlace.ts";
import { useServers } from "../servers/queries.ts";
import "./welcome.css";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { common } from "../i18n/catalogs/common.ts";

export function WorkspaceIndexPage() {
  const t = useT(shell);
  const tc = useT(common);
  const user = useSession((state) => state.user);
  const userId = useUserId();
  const remembered = useLastPlace((state) => state.byUser[userId]);
  const servers = useServers();
  const { isPending, isError, isFetching, refetch } = servers;
  const dms = useDms();
  const [creating, setCreating] = useState(false);
  const installHint = useInstallation(installHintUseful);

  const place = startPlace(
    remembered,
    { rows: servers.data, settled: listSettled(servers) },
    { rows: dms.data, settled: listSettled(dms) },
  );
  // A server being created enters the list before its form's success
  // handler runs; that handler navigates and opens the invite dialog, so a
  // redirect now would unmount the form and lose both (GEL-423). The form
  // closes the dialog when it is done.
  if (place?.kind === "server" && !creating) {
    return <Redirect to="/s/$serverId" params={{ serverId: place.id }} />;
  }
  if (place?.kind === "dm") {
    return <Redirect to="/d/$channelId" params={{ channelId: place.id }} />;
  }

  if ((isPending || place === undefined) && !isError) {
    // First load only; afterwards the list is cached.
    return <MainSkeleton kind="overview" />;
  }

  return (
    <>
      {/* The header line other pages have, with the channel list's button. */}
      <div className="page-header-line" aria-hidden="true" />
      <section className="welcome">
        <h1 className="welcome__title">
          {user
            ? t("welcome.titleNamed", { name: user.name })
            : t("welcome.title")}
        </h1>
        {isError ? (
          // Its own element, mounted with the failure: a role added to an
          // existing node together with its text is not reliably announced.
          <div className="welcome__error">
            <p key="error" role="alert">
              {t("welcome.loadFailed")}
            </p>
            <Button
              size="sm"
              pending={isFetching}
              pendingLabel={tc("loading")}
              onClick={() => void refetch()}
            >
              {tc("tryAgain")}
            </Button>
          </div>
        ) : null}
        <div className="welcome__choices">
          <article className="welcome-card">
            <h2>{t("welcome.create.title")}</h2>
            <p>{t("welcome.create.lead")}</p>
            <Button
              variant="primary"
              size="lg"
              className="welcome-card__action"
              onClick={() => setCreating(true)}
            >
              {t("welcome.create.action")}
            </Button>
          </article>
          <article className="welcome-card">
            <h2>{t("welcome.join.title")}</h2>
            <JoinServerForm inline />
          </article>
        </div>
        <div className="welcome__next">
          {user && !user.avatar_url ? (
            <Link
              to="/settings/$area"
              params={{ area: "profile" }}
              className="welcome__next-link"
            >
              {t("welcome.setAvatar")}
            </Link>
          ) : null}
          {installHint ? <InstallDisclosure /> : null}
        </div>
        <CreateServerDialog
          open={creating}
          onClose={() => setCreating(false)}
        />
      </section>
    </>
  );
}
