// "Status setzen" from the account menu: the emoji, the text and when it ends
// (GEL-111), saved on their own.

import { useId, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import {
  editedProfileFields,
  fieldMessage,
  fieldMessages,
  validateCardForm,
  withProfileEdit,
  type ProfileEdits,
} from "../auth/rules.ts";
import {
  claimProfileWrite,
  updateProfile,
  useProfileWrites,
} from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { statusPatch } from "../profile/status.ts";
import { Modal } from "./Modal.tsx";
import { StatusEditor, type StatusErrors } from "./StatusEditor.tsx";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";

export function StatusDialog({
  user,
  open,
  onClose,
}: {
  user: User;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(shell);
  const tc = useT(common);
  const formId = useId();
  const [saving, setSaving] = useState(false);
  const busy = useProfileWrites((state) => state.pending > 0);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("userPanel.status")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={busy && !saving}
            pending={saving}
            pendingLabel={t("userPanel.saving")}
          >
            {tc("save")}
          </Button>
        </>
      }
    >
      {open ? (
        <StatusForm
          id={formId}
          user={user}
          onSaving={setSaving}
          onDone={onClose}
        />
      ) : null}
    </Modal>
  );
}

function StatusForm({
  id,
  user,
  onSaving,
  onDone,
}: {
  id: string;
  user: User;
  onSaving: (saving: boolean) => void;
  onDone: () => void;
}) {
  const t = useT(shell);
  const tc = useT(common);
  const [edits, setEdits] = useState<ProfileEdits>({});
  const [errors, setErrors] = useState<StatusErrors>({});
  const status = useInlineStatus();

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    // As of now: the saved status may have ended since the last render.
    const now = new Date();
    const fields = editedProfileFields(user, edits, now);
    const patch = statusPatch(fields.status, user, now);
    if (Object.keys(patch).length === 0) return onDone();
    const code = validateCardForm(fields).status_text;
    if (code) {
      setErrors({ status_text: fieldMessage("status_text", code) });
      return;
    }
    // One profile write at a time, like the profile forms.
    const release = claimProfileWrite();
    if (!release) return;
    setErrors({});
    onSaving(true);
    try {
      // "Heute" and the lengths count from now, not from opening the dialog.
      await updateProfile(patch);
      onDone();
    } catch (error) {
      if (error instanceof ApiError && Object.keys(error.fields).length > 0)
        setErrors(fieldMessages(error.fields));
      else status.show({ tone: "error", message: tc("notSaved") });
    } finally {
      release();
      onSaving(false);
    }
  };

  return (
    <form id={id} onSubmit={onSubmit} noValidate>
      <StatusEditor
        id="user-status-text"
        label={t("userPanel.status")}
        hideLabel
        value={editedProfileFields(user, edits).status}
        onChange={(next) => {
          setEdits((current) => withProfileEdit(current, "status", next, user));
          setErrors({});
        }}
        savedUntil={user.status_until}
        errors={errors}
        autoFocus
      />
      <InlineStatus status={status.status} />
    </form>
  );
}
