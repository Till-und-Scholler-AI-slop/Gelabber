// The servers in the way of deleting or deactivating the account (#519,
// GEL-287): each is handed to another member or deleted right here, and
// drops off the list once that is done (GEL-291).

import { useId, useState, type FormEvent } from "react";

import { useUserId } from "../auth/scope.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { Field } from "../components/Field.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { transferCandidates } from "../pages/serverSettingsSections.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { useDeleteServer, useServer } from "../servers/queries.ts";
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
  // The members to hand it to; the server list has no member count either.
  const detail = useServer(server.id).data;
  const count = server.member_count ?? detail?.members.length;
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
        server={server}
        open={open === "delete"}
        onClose={() => setOpen(null)}
        onDeleted={onSettled}
      />
    </ActionRow>
  );
}

/** "Server löschen", confirmed by typing the server's name. */
export function DeleteServerDialog({
  server,
  open,
  onClose,
  onDeleted,
}: {
  server: OwnedServer;
  open: boolean;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const t = useT(account);
  const ts = useT(serverSettings);
  const tc = useT(common);
  const userId = useUserId();
  const forget = useLastChannel((s) => s.forget);
  const remove = useDeleteServer();
  const leadId = useId();
  const [name, setName] = useState("");
  const [wrong, setWrong] = useState(false);

  const close = () => {
    setName("");
    setWrong(false);
    onClose();
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (name.trim() !== server.name.trim()) {
      setWrong(true);
      return;
    }
    // Optimistic, as in the server settings: off the rail at once, back
    // with a notice when the API refuses.
    remove.mutate(server.id, { onSuccess: onDeleted });
    forget(userId, server.id);
    close();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={ts("danger.deleteTitle", { name: server.name })}
      describedBy={leadId}
      dirty={name !== ""}
    >
      <form onSubmit={onSubmit} noValidate className="settings-form">
        <p id={leadId} className="settings-hint">
          {ts("danger.deleteMessage")}
        </p>
        <Field
          id="delete-server-name"
          label={t("delete.owned.typeName")}
          autoComplete="off"
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            setWrong(false);
          }}
          error={wrong ? t("delete.owned.nameWrong") : undefined}
        />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <Button type="submit" variant="danger">
            {ts("danger.delete")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
