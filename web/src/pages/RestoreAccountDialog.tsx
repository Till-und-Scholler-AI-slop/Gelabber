// The question after signing in to an account its owner deactivated
// (GEL-287) or deleted, while the deletion waits (GEL-291): "Konto
// wiederherstellen" sends the same sign-in again with `restore`,
// "Abbrechen" sends nothing and the account stays as it is.

import { useId } from "react";

import type { Deactivation } from "../auth/restore.ts";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { formatDate } from "../i18n/format.ts";

export function RestoreAccountDialog<Refused extends Deactivation>({
  refused,
  pending,
  onRestore,
  onCancel,
}: {
  /** The sign-in the API refused as `account_deactivated`; open while set. */
  refused: Refused | null;
  /** The sign-in is on its way again. */
  pending: boolean;
  onRestore: (refused: Refused) => void;
  onCancel: () => void;
}) {
  const t = useT(auth);
  const leadId = useId();
  const until = refused?.until ?? null;
  return (
    <Modal
      open={refused !== null}
      onClose={onCancel}
      title={t(until ? "restore.deletionTitle" : "restore.title")}
      describedBy={leadId}
      footer={
        <>
          <GhostButton onClick={onCancel}>{t("restore.cancel")}</GhostButton>
          <Button
            variant="primary"
            initialFocus
            pending={pending}
            pendingLabel={t("login.submitting")}
            onClick={() => {
              if (refused !== null) onRestore(refused);
            }}
          >
            {t("restore.submit")}
          </Button>
        </>
      }
    >
      <p id={leadId} className="text-lr-muted">
        {until
          ? t("restore.deletionLead", { date: formatDate(until) })
          : t("restore.lead")}
      </p>
    </Modal>
  );
}
