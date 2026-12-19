// The date and time a message is scheduled for, or moved to.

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

export function TimeDialog({ open, onClose, title, ...form }: TimeDialogProps) {
  return (
    <Modal open={open} onClose={onClose} title={title}>
      {open ? <TimeForm onClose={onClose} {...form} /> : null}
    </Modal>
  );
}

function TimeForm({
  onClose,
  confirmLabel,
  current,
  onConfirm,
}: Omit<TimeDialogProps, "open" | "title">) {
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
    const problem = timeProblem(at, Date.now());
    if (at === null || problem) {
      setError(fieldMessage("send_at", problem ?? "too_soon"));
      document.getElementById(id)?.focus();
      return;
    }
    onClose();
    onConfirm(at);
  };
  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      <Field
        id={id}
        label={t("schedule.when")}
        type="datetime-local"
        autoFocus
        min={localDateTime(new Date(opened.getTime() + EARLIEST_MS))}
        max={localDateTime(new Date(opened.getTime() + LATEST_MS))}
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
          setError(undefined);
        }}
        error={error}
      />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button type="submit" variant="primary">
          {confirmLabel}
        </Button>
      </div>
    </form>
  );
}
