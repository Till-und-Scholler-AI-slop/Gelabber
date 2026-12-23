// The servers in the way of deleting or deactivating the account (#519,
// GEL-287): each is handed to another member or deleted right here, and
// drops off the list once that is done (GEL-291).

import { useId, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { transferCandidates } from "../pages/serverSettingsSections.ts";
import { DeleteServerDialog } from "../servers/DeleteServerDialog.tsx";
import { useLastChannel } from "../servers/lastChannel.ts";
import { useDeleteServer, useServer } from "../servers/queries.ts";
import { peopleCount } from "../servers/roles.ts";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import type { OwnedServer } from "./deletion.ts";

export function OwnedServersDialog({
  title,
  lead,
  servers,
  open,
  onClose,
  onSettled,
}: {
  title: string;
  lead: string;
  servers: OwnedServer[];
  open: boolean;
  onClose: () => void;
  /** The server was handed over or deleted. */
  onSettled: (serverId: string) => void;
}) {
  const tc = useT(common);
  const leadId = useId();
  return (
    <Modal open={open} onClose={onClose} title={title} describedBy={leadId}>
      <div className="settings-form">
        <p id={leadId} className="settings-hint">
          {lead}
        </p>
        <ul className="settings-action-list">
          {servers.map((server) => (
            <OwnedServerRow
              key={server.id}
              server={server}
              onSettled={() => onSettled(server.id)}
            />
          ))}
        </ul>
        <div className="settings-dialog-actions">
          <Button onClick={onClose}>{tc("close")}</Button>
        </div>
      </div>
    </Modal>
  );
}

/** A server in the way: its name, its members, "Übergeben" and "Server
 * löschen". */
function OwnedServerRow({
  server,
  onSettled,
}: {
  server: OwnedServer;
  onSettled: () => void;
}) {
  const t = useT(account);
  const ts = useT(serverSettings);
  const [open, setOpen] = useState<"transfer" | "delete" | null>(null);
  const userId = useUserId();
  const forget = useLastChannel((s) => s.forget);
  const remove = useDeleteServer();
  // The members to hand it to; the server list has no member count either.
  const detail = useServer(server.id).data;
  const count = server.member_count ?? (detail && peopleCount(detail));
  const nobody = detail ? transferCandidates(detail).length === 0 : true;
  return (
    <ActionRow
      title={server.name}
      hint={count === undefined ? "" : t("delete.owned.members", { count })}
      status={null}
      action={(describedBy) => (
        <div className="settings-action-row__buttons">
          <Button
            size="sm"
            aria-describedby={describedBy}
            disabled={nobody}
            onClick={() => setOpen("transfer")}
          >
            {ts("transfer.open")}
          </Button>
          <Button
            size="sm"
            variant="danger-outline"
            aria-describedby={describedBy}
            onClick={() => setOpen("delete")}
          >
            {ts("danger.delete")}
          </Button>
        </div>
      )}
    >
      {detail ? (
        <TransferDialog
          server={detail}
          open={open === "transfer"}
          onClose={() => setOpen(null)}
          onTransferred={onSettled}
        />
      ) : null}
      <DeleteServerDialog
        name={server.name}
        open={open === "delete"}
        onClose={() => setOpen(null)}
        onDelete={() => {
          // Optimistic, as in the server settings: off the rail at once,
          // back with a notice when the API refuses.
          remove.mutate(server.id, { onSuccess: onSettled });
          forget(userId, server.id);
        }}
      />
    </ActionRow>
  );
}
