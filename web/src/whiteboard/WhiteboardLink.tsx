// The ways to a server's whiteboard, from its overview and from the header
// of a voice channel.

import { Link } from "@tanstack/react-router";

import { WhiteboardIcon } from "../components/Icons.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import type { ServerDetail } from "../servers/types.ts";

declare module "@tanstack/history" {
  interface HistoryState {
    /** The voice channel the whiteboard was opened from. */
    whiteboardFrom?: string;
  }
}

/** `from`: the voice channel whose header shows it, as an icon. */
export function WhiteboardLink({
  server,
  from,
  className,
}: {
  server: ServerDetail;
  from?: string;
  className?: string;
}) {
  const t = useT(servers);
  // A v0.31 server has none (remove in v0.33).
  if (!server.whiteboard) return null;
  const label = t("whiteboard.title");
  return (
    <Link
      to="/s/$serverId/whiteboard"
      params={{ serverId: server.id }}
      state={from ? { whiteboardFrom: from } : {}}
      className={
        from ? "lr-header-icon" : buttonClass({ size: "sm", className })
      }
      aria-label={from ? label : undefined}
      title={from ? label : undefined}
    >
      <WhiteboardIcon size={from ? 18 : 16} />
      {from ? null : label}
    </Link>
  );
}
