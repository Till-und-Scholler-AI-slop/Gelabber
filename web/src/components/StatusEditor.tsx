// The status editor of the status dialog and of Settings › Profil (GEL-111):
// one emoji from the standard set, the text, and when it is cleared.

import { useState, type ReactNode } from "react";

import { STATUS_TEXT_MAX } from "../auth/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import {
  untilLabel,
  type StatusDraft,
  type StatusEnd,
} from "../profile/status.ts";
import { MUTES } from "./notificationActions.ts";
import { StandardEmojiButton } from "./StandardEmojiButton.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { Input } from "./ui/Input.tsx";
import { Select } from "./ui/Select.tsx";

/** "Status entfernen" in its order: today first, never last. */
const ENDS = [
  "today",
  ...MUTES.flatMap(({ duration }) =>
    duration === "forever" ? [] : [duration],
  ),
  "never",
] as const satisfies readonly StatusEnd[];

export type StatusErrors = {
  status_text?: string | undefined;
  status_emoji?: string | undefined;
  status_until?: string | undefined;
};

export function StatusEditor({
  id,
  label,
  hideLabel = false,
  hint,
  value,
  onChange,
  savedUntil,
  errors,
  autoFocus,
  placeholder,
  action,
}: {
  /** The text field's; the others' derive from it. */
  id: string;
  label: string;
  /** The label is only read out: a dialog's title says it. */
  hideLabel?: boolean;
  hint?: string | undefined;
  value: StatusDraft;
  onChange: (draft: StatusDraft) => void;
  /** The saved status's end: "Bis 18:30" keeps it. */
  savedUntil: string | null | undefined;
  errors: StatusErrors;
  /** Focus starts in the text field, not on the emoji button before it. */
  autoFocus?: boolean;
  /** In place on the profile card: what an empty text is for, and "Clear
   * after" only once there is a status. */
  placeholder?: string;
  /** Next to "Status entfernen", such as a save button. */
  action?: ReactNode;
}) {
  const t = useT(shell);
  const textError = errors.status_text ?? errors.status_emoji;
  const endId = `${id}-end`;
  // Taken when the editor opens, like the draft it edits.
  const [opened] = useState(() => new Date());
  const kept =
    savedUntil && Date.parse(savedUntil) > opened.getTime() ? savedUntil : null;
  const endLabel = (end: StatusEnd): string => {
    switch (end) {
      case "today":
        return t("status.end.today");
      case "never":
        return t("status.end.never");
      case "kept":
        return kept ? untilLabel(kept, opened) : "";
      default:
        return MUTES.find(({ duration }) => duration === end)?.label ?? end;
    }
  };
  const ends: readonly StatusEnd[] = kept ? ["kept", ...ENDS] : ENDS;

  return (
    <div
      className={
        placeholder ? "status-editor status-editor--placed" : "status-editor"
      }
    >
      <label htmlFor={id} className={hideLabel ? "sr-only" : "ui-label"}>
        {label}
      </label>
      <div className="status-editor__text">
        <StandardEmojiButton
          title={t("status.emoji.title")}
          value={value.emoji}
          onChange={(emoji) => onChange({ ...value, emoji })}
        />
        <Input
          id={id}
          autoFocus={autoFocus}
          value={value.text}
          placeholder={placeholder}
          maxLength={STATUS_TEXT_MAX}
          invalid={Boolean(textError)}
          aria-describedby={fieldDescription(id, { error: textError, hint })}
          onChange={(event) => onChange({ ...value, text: event.target.value })}
        />
      </div>
      {textError ? (
        <p id={`${id}-error`} className="ui-field-error">
          {textError}
        </p>
      ) : hint ? (
        <p id={`${id}-hint`} className="ui-hint">
          {hint}
        </p>
      ) : null}
      {placeholder && !value.text && !value.emoji ? null : (
        <>
          <label htmlFor={endId} className="ui-label">
            {t("status.end")}
          </label>
          <div className="status-editor__end">
            <Select
              id={endId}
              value={value.end}
              invalid={Boolean(errors.status_until)}
              aria-describedby={
                errors.status_until ? `${endId}-error` : undefined
              }
              onChange={(event) =>
                onChange({ ...value, end: event.target.value as StatusEnd })
              }
            >
              {ends.map((end) => (
                <option key={end} value={end}>
                  {endLabel(end)}
                </option>
              ))}
            </Select>
            {action}
          </div>
        </>
      )}
      {errors.status_until ? (
        <p id={`${endId}-error`} className="ui-field-error">
          {errors.status_until}
        </p>
      ) : null}
    </div>
  );
}
