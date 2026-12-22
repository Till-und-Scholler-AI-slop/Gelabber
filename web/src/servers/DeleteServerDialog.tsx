import { useId, useState, type FormEvent } from "react";

import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { namesServer } from "./rules.ts";
import { ServerNameField } from "./ServerNameField.tsx";

/** "Server löschen", confirmed by typing the server's name. */
export function DeleteServerDialog({
  name,
  open,
  onClose,
  onDelete,
}: {
  name: string;
  open: boolean;
  onClose: () => void;
  /** The name was typed: deletes the server. */
  onDelete: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const leadId = useId();
  const [typed, setTyped] = useState("");
  const close = () => {
    setTyped("");
    onClose();
  };
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!namesServer(typed, name)) return;
    close();
    onDelete();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={t("danger.deleteTitle", { name })}
      describedBy={leadId}
      dirty={typed !== ""}
    >
      <form onSubmit={onSubmit} noValidate className="settings-form">
        <p id={leadId} className="settings-hint">
          {t("danger.deleteMessage")}
        </p>
        <ServerNameField
          id="delete-server-name"
          name={name}
          value={typed}
          onChange={setTyped}
        />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <Button
            type="submit"
            variant="danger"
            disabled={!namesServer(typed, name)}
          >
            {t("danger.delete")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
