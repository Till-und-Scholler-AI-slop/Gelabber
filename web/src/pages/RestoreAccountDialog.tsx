// The question after signing in to an account its owner deactivated
// (GEL-287): "Konto wiederherstellen" sends the same sign-in again with
// `restore`, "Abbrechen" sends nothing and the account stays deactivated.

import { useId } from "react";

import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";

export function RestoreAccountDialog<Refused>({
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
  return (
    <Modal
      open={refused !== null}
      onClose={onCancel}
      title={t("restore.title")}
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
        {t("restore.lead")}
      </p>
    </Modal>
  );
}
