// The whiteboard's page (docs/native/ui-whiteboard.md §2): its header over
// the board. In a call it is the picture in front on the stage
// (`onClose`), where its two buttons lie in the corner.

import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { useStore } from "zustand";

import { useUserId } from "../auth/scope.ts";
import "../components/chat.css";
import { confirmAction } from "../components/confirm.ts";
import {
  CloseIcon,
  MoreIcon,
  TrashIcon,
  WhiteboardIcon,
} from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { roles } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { CallMenu, CallMenuItem } from "../voice/callMenu.tsx";
import { can } from "../servers/permissions.ts";
import { usePreview } from "../servers/preview.ts";
import { holdSentence, useActiveHold } from "../servers/timeout.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Board } from "./board.ts";
import { Surface } from "./Surface.tsx";
import "./whiteboard.css";

export function Whiteboard({
  server,
  onClose,
}: {
  server: ServerDetail;
  /** On the stage of a call: takes the board off it. */
  onClose?: () => void;
}) {
  const t = useT(servers);
  const me = useUserId() ?? "";
  const [board] = useState(() => new Board(server.id, me));
  useEffect(() => board.open(), [board]);
  const status = useStore(board.view, (view) => view.status);
  const partial = useStore(board.view, (view) => view.partial);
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
  const more = manages ? (
    <BoardMenu
      ready={status === "ready" && !partial}
      onClear={() => void clear()}
    />
  ) : null;
  const body =
    status === "failed" ? (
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
    );
  if (onClose)
    return (
      <section
        className="whiteboard-on-stage"
        aria-label={t("whiteboard.title")}
      >
        {body}
        <div className="whiteboard-corner">
          {more}
          <IconButton
            size="sm"
            label={t("whiteboard.close")}
            icon={<CloseIcon size={18} />}
            onClick={onClose}
          />
        </div>
      </section>
    );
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
        {more}
        <CloseButton server={server} />
      </header>
      {body}
    </div>
  );
}

/** "Leeren" behind "…", away from the tools. */
function BoardMenu({
  ready,
  onClear,
}: {
  ready: boolean;
  onClear: () => void;
}) {
  const t = useT(servers);
  const tv = useT(voice);
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const label = tv("view.options");
  return (
    <>
      <IconButton
        ref={anchor}
        size="sm"
        label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        icon={<MoreIcon size={18} />}
        onClick={() => setOpen((was) => !was)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={label}
        role="menu"
        placement="bottom-end"
      >
        <CallMenu>
          <CallMenuItem
            icon={<TrashIcon size={16} />}
            label={t("whiteboard.clear")}
            danger
            disabled={!ready}
            onSelect={() => {
              setOpen(false);
              onClear();
            }}
          />
        </CallMenu>
      </Popover>
    </>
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

/** Back to the overview. */
function CloseButton({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const navigate = useNavigate();
  const close = () =>
    void navigate({ to: "/s/$serverId", params: { serverId: server.id } });
  return (
    <IconButton
      label={t("whiteboard.close")}
      icon={<CloseIcon size={18} />}
      onClick={close}
    />
  );
}
