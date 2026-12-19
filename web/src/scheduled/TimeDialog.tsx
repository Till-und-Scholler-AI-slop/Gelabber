// The date and time a message is scheduled for, or moved to, and the same
// form for a reminder (bookmarks/ReminderDialog.tsx).

import { useId, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { Field } from "../components/Field.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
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
  ...form
}: TimeDialogProps) {
  return (
    <Modal open={open} onClose={onClose} title={title}>
      {open ? (
        <TimeForm
          {...form}
          field="send_at"
          autoFocus
          onClose={onClose}
          onConfirm={(sendAt) => {
            onClose();
            onConfirm(sendAt);
          }}
        />
      ) : null}
    </Modal>
  );
}

export function TimeForm({
  field,
  latest = LATEST_MS,
  autoFocus,
  pending,
  onClose,
  confirmLabel,
  current,
  onConfirm,
}: {
  /** As the server names it, for what is wrong with the time. */
  field: "send_at" | "remind_at";
  /** How far ahead the time may be, in ms. */
  latest?: number;
  autoFocus?: boolean;
  pending?: boolean;
  onClose: () => void;
  confirmLabel: string;
  /** Where it starts, if that is still ahead. */
  current?: string;
  onConfirm: (at: Date) => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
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
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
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
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button type="submit" variant="primary" pending={pending}>
          {confirmLabel}
        </Button>
      </div>
    </form>
  );
}
