// Server settings › Weitergeben oder löschen: the owner's template link,
// handing the server to a member (#519), and deleting it.

import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";

import { useSession } from "../auth/session.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { SettingsGroup } from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { DeleteServerDialog } from "../servers/DeleteServerDialog.tsx";
import { useLastChannel } from "../servers/lastChannel.ts";
import { useDeleteServer } from "../servers/queries.ts";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import type { ServerDetail } from "../servers/types.ts";
import { transferCandidates } from "./serverSettingsPages.ts";
import { TemplatePanel } from "./ServerTemplate.tsx";

export function ServerHandover({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  return (
    <>
      <SettingsGroup setting="template" title={t("section.template")}>
        <TemplatePanel serverId={server.id} />
      </SettingsGroup>
      <ul className="setting-group">
        <TransferRow server={server} />
        <DeleteRow server={server} />
      </ul>
    </>
  );
}

function TransferRow({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const [open, setOpen] = useState(false);
  const none = transferCandidates(server).length === 0;
  return (
    <ActionRow
      setting="transfer"
      title={t("transfer.title")}
      hint={none ? t("transfer.noMember") : t("transfer.hint")}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          disabled={none}
          onClick={() => setOpen(true)}
        >
          {t("transfer.open")}
        </Button>
      )}
    >
      <TransferDialog
        server={server}
        open={open}
        onClose={() => setOpen(false)}
      />
    </ActionRow>
  );
}

function DeleteRow({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const navigate = useNavigate();
  const userId = useSession((s) => s.user?.id);
  const forget = useLastChannel((s) => s.forget);
  const remove = useDeleteServer();
  const [deleting, setDeleting] = useState(false);
  return (
    <ActionRow
      setting="delete"
      title={t("danger.delete")}
      hint={t("danger.ownerHint")}
      action={(describedBy) => (
        <Button
          size="sm"
          variant="danger-outline"
          aria-describedby={describedBy}
          onClick={() => setDeleting(true)}
        >
          {t("danger.delete")}
        </Button>
      )}
    >
      <DeleteServerDialog
        name={server.name}
        open={deleting}
        onClose={() => setDeleting(false)}
        onDelete={() => {
          remove.mutate(server.id);
          // Optimistic: the server is already gone from the rail, and what
          // its forms hold with it.
          if (userId) forget(userId, server.id);
          void navigate({ to: "/", replace: true, ignoreBlocker: true });
        }}
      />
    </ActionRow>
  );
}
