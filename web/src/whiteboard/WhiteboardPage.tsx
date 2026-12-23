// `/s/$serverId/whiteboard`: the server's whiteboard (GEL-284), in place of
// a channel.

import { useParams } from "@tanstack/react-router";

import { LoadError } from "../components/LoadError.tsx";
import { Redirect } from "../components/Redirect.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { usePlaceTitle } from "../messages/unreadIndicators.ts";
import { InServer } from "../people/InServer.tsx";
import { useServer } from "../servers/queries.ts";
import { WhiteboardPart } from "./whiteboardPart.ts";

export function WhiteboardPage() {
  const { serverId } = useParams({
    from: "/workspace/s/$serverId/whiteboard",
  });
  const { data: server, error, isFetching, refetch } = useServer(serverId);
  const t = useT(servers);
  usePlaceTitle(server ? `${t("whiteboard.title")} · ${server.name}` : null);
  if (!server)
    return error ? (
      <div className="p-6">
        <LoadError
          message={t("load.server")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    ) : (
      <MainSkeleton kind="overview" />
    );
  // A v0.31 server has no whiteboard (remove in v0.33). What this device
  // kept of the server may be from before the update.
  if (!server.whiteboard)
    return server.saved ? (
      <MainSkeleton kind="overview" />
    ) : (
      <Redirect to="/s/$serverId" params={{ serverId }} />
    );
  return (
    <InServer server={server}>
      <WhiteboardPart.Component
        key={server.id}
        server={server}
        fallback={<MainSkeleton kind="overview" />}
      />
    </InServer>
  );
}
