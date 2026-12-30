// `/`: reopen the server or DM the user was in last (else the first
// server). Someone who has none yet names their own here and is in its
// voice channel one click later.

import { Link } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useNewServerSubmit } from "../components/CreateServerForm.tsx";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Redirect } from "../components/Redirect.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { useDirectoryStatus } from "../discover/queries.ts";
import { useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { listSettled } from "../saved/copy.ts";
import { openJoinDialog } from "../servers/joinDialog.ts";
import { startPlace, useLastPlace } from "../servers/lastPlace.ts";
import { FRIENDS_LAYOUT } from "../servers/newServer.ts";
import { useServers } from "../servers/queries.ts";
import { channelOrder } from "../servers/rows.ts";
import { joinChannel } from "../voice/joinChannel.ts";
import "./welcome.css";

export function WorkspaceIndexPage() {
  const t = useT(shell);
  const userId = useUserId();
  const remembered = useLastPlace((state) => state.byUser[userId]);
  const servers = useServers();
  const { isPending, isError, isFetching, refetch } = servers;
  const dms = useDms();
  const [creating, setCreating] = useState(false);

  const place = startPlace(
    remembered,
    { rows: servers.data, settled: listSettled(servers) },
    { rows: dms.data, settled: listSettled(dms) },
  );
  // A server being created enters the list before its form's success
  // handler runs; that handler opens it and joins its voice channel, so a
  // redirect now would unmount the form and lose both (GEL-423).
  if (place?.kind === "server" && !creating) {
    return <Redirect to="/s/$serverId" params={{ serverId: place.id }} />;
  }
  if (place?.kind === "dm" && !creating) {
    return <Redirect to="/d/$channelId" params={{ channelId: place.id }} />;
  }

  if ((isPending || place === undefined) && !isError && !creating) {
    // First load only; afterwards the list is cached.
    return <MainSkeleton kind="overview" />;
  }

  return (
    <>
      {/* The header line other pages have, with the channel list's button. */}
      <div className="page-header-line" aria-hidden="true" />
      <section className="welcome">
        {isError && !creating ? (
          <LoadError
            message={t("welcome.loadFailed")}
            pending={isFetching}
            onRetry={() => void refetch()}
          />
        ) : (
          <FirstServer onCreating={setCreating} />
        )}
      </section>
    </>
  );
}

function FirstServer({
  onCreating,
}: {
  onCreating: (creating: boolean) => void;
}) {
  const t = useT(shell);
  const ts = useT(serverTexts);
  const user = useSession((state) => state.user);
  const { data: directory } = useDirectoryStatus();
  const [name, setName] = useState(() => {
    const person = user?.name.trim() ?? "";
    if (!person) return "";
    return t(/[sßxz]$/.test(person) ? "first.nameS" : "first.name", {
      name: person,
    });
  });
  const { create, errors, clearField, pending } = useNewServerSubmit({
    onCreated: (server) => {
      const room = channelOrder(server).find((c) => c.kind === "voice");
      if (room) joinChannel(server, room);
    },
    onFailed: () => onCreating(false),
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (create(name, FRIENDS_LAYOUT)) onCreating(true);
  };

  return (
    <form className="welcome__form" onSubmit={onSubmit} noValidate>
      <h1 id="first-server-title">{t("first.title")}</h1>
      <Field
        id="first-server-name"
        aria-labelledby="first-server-title"
        label={null}
        type="text"
        autoComplete="off"
        autoFocus
        // The suggestion is selected: typing puts another in its place.
        onFocus={(event) => event.target.select()}
        maxLength={100}
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <SubmitButton
        size="lg"
        pending={pending}
        pendingLabel={ts("form.creating")}
        aria-disabled={!name.trim() || undefined}
      >
        {t("first.create")}
      </SubmitButton>
      <div className="welcome__other">
        <button type="button" onClick={() => openJoinDialog()}>
          {t("first.invited")}
        </button>
        {directory?.enabled ? (
          <Link to="/discover">{ts("join.discover")}</Link>
        ) : null}
      </div>
    </form>
  );
}
