// The date and time a message is scheduled for, or moved to, and the same
// form for a reminder (bookmarks/ReminderDialog.tsx).

import { useId, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { Field } from "../components/Field.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { fromLocalDateTime, localDateTime } from "../lib/localDateTime.ts";
import { EARLIEST_MS, LATEST_MS, suggestedTime, timeProblem } from "./times.ts";

type TimeDialogProps = {
  open: boolean;
  onClose: () => void;
  title: string;
  confirmLabel: string;
  /** Where it starts, if that is still ahead. */
  current?: string;
  /** The dialog is closed by then. */
  onConfirm: (sendAt: Date) => void;
};

export function TimeDialog({
  open,
  onClose,
  onConfirm,
  title,
  confirmLabel,
  current,
}: TimeDialogProps) {
  const formId = useId();
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={title}
      footer={
        <TimeActions form={formId} onClose={onClose} label={confirmLabel} />
      }
    >
      {open ? (
        <TimeForm
          id={formId}
          current={current}
          field="send_at"
          autoFocus
          onConfirm={(sendAt) => {
            onClose();
            onConfirm(sendAt);
          }}
        />
      ) : null}
    </Modal>
  );
}

/** The foot of a dialog that asks for a time. */
export function TimeActions({
  form,
  label,
  pending,
  onClose,
}: {
  form: string;
  label: string;
  pending?: boolean;
  onClose: () => void;
}) {
  const tc = useT(common);
  return (
    <>
      <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
      <Button type="submit" form={form} variant="primary" pending={pending}>
        {label}
      </Button>
    </>
  );
}

export function TimeForm({
  field,
  latest = LATEST_MS,
  autoFocus,
  id: formId,
  current,
  onConfirm,
}: {
  /** The form's, for the buttons in the dialog's foot. */
  id: string;
  /** As the server names it, for what is wrong with the time. */
  field: "send_at" | "remind_at";
  /** How far ahead the time may be, in ms. */
  latest?: number;
  autoFocus?: boolean;
  /** Where it starts, if that is still ahead. */
  current?: string | undefined;
  onConfirm: (at: Date) => void;
}) {
  const t = useT(chat);
  const id = useId();
  const [opened] = useState(() => new Date());
  const [value, setValue] = useState(() => {
    const at = current ? new Date(current) : opened;
    return localDateTime(at > opened ? at : suggestedTime(opened));
  });
  const [error, setError] = useState<string>();
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const at = fromLocalDateTime(value);
    const problem = timeProblem(at, Date.now(), latest);
    if (at === null || problem) {
      setError(fieldMessage(field, problem ?? "too_soon"));
      document.getElementById(id)?.focus();
      return;
    }
    onConfirm(at);
  };
  return (
    <form id={formId} onSubmit={onSubmit} noValidate>
      <Field
        id={id}
        label={t("schedule.when")}
        type="datetime-local"
        autoFocus={autoFocus}
        min={localDateTime(new Date(opened.getTime() + EARLIEST_MS))}
        max={localDateTime(new Date(opened.getTime() + latest))}
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
          setError(undefined);
        }}
        error={error}
      />
    </form>
  );
}
