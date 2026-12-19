// "Zeit einfügen" (GEL-338): a date and time, and how the message writes it.

import { useId, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { fromLocalDateTime, localDateTime } from "../lib/localDateTime.ts";
import type { TimeStyle } from "../messages/markdown.ts";
import { formatMoment } from "./messageTime.ts";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { FormField } from "./ui/FormField.tsx";
import { Input } from "./ui/Input.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";

const STYLES = [
  { style: "t", label: "time.styleClock" },
  { style: "f", label: "time.styleDate" },
  { style: "R", label: "time.styleRelative" },
] as const satisfies readonly { style: TimeStyle; label: string }[];

/** The next full hour. */
function nextHour(): Date {
  const at = new Date();
  at.setHours(at.getHours() + 1, 0, 0, 0);
  return at;
}

export function TimeDialog({
  onInsert,
  onClose,
}: {
  /** Takes the time as a message holds it, `<t:1795287600:f>`. */
  onInsert: (token: string) => void;
  onClose: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const ids = useId();
  const [value, setValue] = useState(() => localDateTime(nextHour()));
  const [style, setStyle] = useState<TimeStyle>("f");
  const picked = fromLocalDateTime(value);
  const at = picked && Math.floor(picked.getTime() / 1000);
  const formId = `${ids}-form`;
  return (
    <Modal
      open
      onClose={onClose}
      title={t("time.insert")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={at === null}
          >
            {t("time.insertButton")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="lr-time-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (at !== null) onInsert(`<t:${at}:${style}>`);
        }}
      >
        <FormField id={`${ids}-at`} label={t("time.at")} hint={t("time.hint")}>
          <Input
            id={`${ids}-at`}
            type="datetime-local"
            required
            max="9999-12-31T23:59"
            autoFocus
            value={value}
            aria-describedby={`${ids}-at-hint`}
            onChange={(event) => setValue(event.target.value)}
          />
        </FormField>
        <fieldset className="lr-time-styles">
          <legend className="ui-label">{t("time.style")}</legend>
          {STYLES.map(({ style: option, label }) => (
            <RadioCard
              key={option}
              name={`${ids}-style`}
              label={t(label)}
              description={at === null ? null : formatMoment(at, option)}
              checked={option === style}
              onChange={() => setStyle(option)}
            />
          ))}
        </fieldset>
      </form>
    </Modal>
  );
}
