// "Server übergeben" (#519): the server settings' Gefahrenzone and the
// servers in the way of deleting or deactivating the account (GEL-291).

import { useRef, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmAction } from "../components/confirm.ts";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { transferCandidates } from "../pages/serverSettingsSections.ts";
import { useTransferServer } from "./queries.ts";
import type { ServerDetail } from "./types.ts";

/** Pick the new owner; a confirmation names them before anything is sent. */
export function TransferDialog({
  server,
  open,
  onClose,
  onTransferred,
}: {
  server: ServerDetail;
  open: boolean;
  onClose: () => void;
  /** After the server changed hands, once the dialog closed. */
  onTransferred?: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const candidates = transferCandidates(server);
  const [picked, setPicked] = useState("");
  // The first member until one is picked, or when the picked one has left.
  const chosen =
    candidates.find((member) => member.user_id === picked) ?? candidates[0];
  const { errors, clear, clearField, fromError } = useFormErrors(form);
  const transfer = useTransferServer(server.id);

  const close = () => {
    setPicked("");
    clear();
    onClose();
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!chosen || transfer.isPending) return;
    if (
      !(await confirmAction({
        title: t("transfer.confirmTitle", {
          server: server.name,
          name: chosen.name,
        }),
        message: t("transfer.confirmMessage"),
        confirmLabel: t("transfer.submit"),
      }))
    )
      return;
    transfer.mutate(chosen.user_id, {
      onSuccess: () => {
        close();
        onTransferred?.();
      },
      onError: fromError,
    });
  };

  return (
    <Modal open={open} onClose={close} title={t("transfer.title")}>
      <form
        ref={form}
        onSubmit={(event) => void onSubmit(event)}
        noValidate
        className="settings-form"
      >
        <FormField
          id="transfer-member"
          label={t("transfer.member")}
          error={errors.fields.user_id}
        >
          <Select
            id="transfer-member"
            value={chosen?.user_id ?? ""}
            invalid={Boolean(errors.fields.user_id)}
            onChange={(event) => {
              setPicked(event.target.value);
              clearField("user_id");
            }}
          >
            {candidates.map((member) => (
              <option key={member.user_id} value={member.user_id}>
                {member.name}
              </option>
            ))}
          </Select>
        </FormField>
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <Button
            type="submit"
            variant="danger"
            disabled={!chosen}
            pending={transfer.isPending}
            pendingLabel={t("transfer.pending")}
          >
            {t("transfer.submit")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
