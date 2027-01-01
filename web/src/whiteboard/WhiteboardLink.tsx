// The way to a server's whiteboard from its overview. In a call it is a
// button of the call bar (VoiceControls.tsx).

import { Link } from "@tanstack/react-router";

import { WhiteboardIcon } from "../components/Icons.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import type { ServerDetail } from "../servers/types.ts";

export function WhiteboardLink({
  server,
  className,
}: {
  server: ServerDetail;
  className?: string;
}) {
  const t = useT(servers);
  return (
    <Link
      to="/s/$serverId/whiteboard"
      params={{ serverId: server.id }}
      className={buttonClass({ size: "sm", className })}
    >
      <WhiteboardIcon size={16} />
      {t("whiteboard.title")}
    </Link>
  );
}
