// The status editor of the account menu and of Settings › Profil (GEL-111):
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
import { SmileIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { MUTES } from "./notificationActions.ts";
import { EmojiPickerLoader } from "./ReactionBar.tsx";
import { NO_SERVER_EMOJI, ServerEmojiContext } from "./serverEmojiContext.ts";
import { Button } from "./ui/Button.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { Input } from "./ui/Input.tsx";
import { Select } from "./ui/Select.tsx";

/** "Clear after" in its order: today first, never last. */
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
  hint,
  value,
  onChange,
  savedUntil,
  errors,
  action,
}: {
  /** The text field's; the others' derive from it. */
  id: string;
  label: string;
  hint?: string | undefined;
  value: StatusDraft;
  onChange: (draft: StatusDraft) => void;
  /** The saved status's end: "Bis 18:30" keeps it. */
  savedUntil: string | null | undefined;
  errors: StatusErrors;
  /** Next to "Clear after", such as a save button. */
  action?: ReactNode;
}) {
  const t = useT(shell);
  const [picking, setPicking] = useState(false);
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
    <div className="status-editor">
      <label htmlFor={id} className="ui-label">
        {label}
      </label>
      <div className="status-editor__text">
        <button
          type="button"
          className="status-editor__emoji"
          aria-haspopup="dialog"
          aria-label={
            value.emoji
              ? t("status.emoji.change", { emoji: value.emoji })
              : t("status.emoji")
          }
          title={t("status.emoji")}
          onClick={() => setPicking(true)}
        >
          {value.emoji ? (
            <span aria-hidden="true">{value.emoji}</span>
          ) : (
            <SmileIcon size={18} />
          )}
        </button>
        <Input
          id={id}
          value={value.text}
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
      <div className="status-editor__end">
        <label htmlFor={endId} className="ui-label">
          {t("status.end")}
        </label>
        <Select
          id={endId}
          value={value.end}
          invalid={Boolean(errors.status_until)}
          aria-describedby={errors.status_until ? `${endId}-error` : undefined}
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
      {errors.status_until ? (
        <p id={`${endId}-error`} className="ui-field-error">
          {errors.status_until}
        </p>
      ) : null}
      <Modal
        open={picking}
        onClose={() => setPicking(false)}
        title={t("status.emoji.title")}
        wide
        footer={
          value.emoji ? (
            <Button
              variant="ghost"
              onClick={() => {
                onChange({ ...value, emoji: "" });
                setPicking(false);
              }}
            >
              {t("status.emoji.remove")}
            </Button>
          ) : undefined
        }
      >
        {picking ? (
          // The standard set only: a status is seen outside any server.
          <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
            <EmojiPickerLoader
              marked={value.emoji ? new Set([value.emoji]) : undefined}
              onSelect={(emoji) => {
                onChange({ ...value, emoji });
                setPicking(false);
              }}
            />
          </ServerEmojiContext.Provider>
        ) : null}
      </Modal>
    </div>
  );
}
