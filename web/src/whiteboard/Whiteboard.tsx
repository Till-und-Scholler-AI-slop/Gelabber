// The whiteboard's page (docs/native/ui-whiteboard.md §2): its header over
// the board.

import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { useStore } from "zustand";

import { useUserId } from "../auth/scope.ts";
import "../components/chat.css";
import { confirmAction } from "../components/confirm.ts";
import { CloseIcon, TrashIcon, WhiteboardIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { roles } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { can } from "../servers/permissions.ts";
import { usePreview } from "../servers/preview.ts";
import { holdSentence, useActiveHold } from "../servers/timeout.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Board } from "./board.ts";
import { Surface } from "./Surface.tsx";
import "./whiteboard.css";

export function Whiteboard({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const me = useUserId() ?? "";
  const [board] = useState(() => new Board(server.id, me));
  useEffect(() => board.open(), [board]);
  const status = useStore(board.view, (view) => view.status);
  const manages = can(server, "manage_server");
  const readOnly = useReadOnly(server);
  const clear = async () => {
    const confirmed = await confirmAction({
      title: t("whiteboard.clearTitle"),
      message: t("whiteboard.clearMessage"),
      confirmLabel: t("whiteboard.clear"),
    });
    if (confirmed) await board.clear();
  };
  return (
    <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
      <header className="lr-channel-header">
        <div className="lr-channel-title">
          <span className="lr-channel-title-server">{server.name}</span>
          <span className="lr-channel-title-name">
            <WhiteboardIcon size={18} />
            <h1>{t("whiteboard.title")}</h1>
          </span>
        </div>
        <span className="lr-channel-header-spacer" />
        {manages ? (
          <Button
            size="sm"
            icon={<TrashIcon size={15} />}
            disabled={status !== "ready"}
            onClick={() => void clear()}
          >
            {t("whiteboard.clear")}
          </Button>
        ) : null}
        <CloseButton server={server} />
      </header>
      {status === "failed" ? (
        <div className="p-6">
          <LoadError
            message={t("whiteboard.loadFailed")}
            onRetry={() => board.reload()}
          />
        </div>
      ) : status === "ready" ? (
        <Surface
          board={board}
          server={server}
          me={me}
          manages={manages}
          readOnly={readOnly}
        />
      ) : (
        <div className="whiteboard" aria-busy="true" />
      )}
    </div>
  );
}

/** Why the user cannot draw, as the composer says why they cannot write. */
function useReadOnly(server: ServerDetail): string | null {
  const t = useT(servers);
  const tr = useT(roles);
  const hold = useActiveHold(server);
  const preview = usePreview(server.id) !== null;
  if (hold) return holdSentence(hold);
  if (!can(server, "send_messages")) return t("whiteboard.readOnly");
  return preview ? tr("preview.composer") : null;
}

/** Back to the voice channel the board was opened from, else to the
 * overview. */
function CloseButton({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const navigate = useNavigate();
  const from = useRouterState({
    select: (state) => state.location.state.whiteboardFrom,
  });
  const close = () =>
    void (server.channels.some((channel) => channel.id === from)
      ? navigate({
          to: "/s/$serverId/c/$channelId",
          params: { serverId: server.id, channelId: from! },
        })
      : navigate({ to: "/s/$serverId", params: { serverId: server.id } }));
  return (
    <IconButton
      label={t("whiteboard.close")}
      icon={<CloseIcon size={18} />}
      onClick={close}
    />
  );
}
