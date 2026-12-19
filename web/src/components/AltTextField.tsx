// The alt text of one picture (#575), as the dialogs before and after
// sending show it: the picture, the hint, the field and its count.

import { useId } from "react";

import {
  ALT_TEXT_MAX,
  altTextLength,
  withoutControls,
} from "../messages/altText.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { Textarea } from "./ui/Textarea.tsx";

export function AltTextField({
  label,
  preview,
  text,
  onChange,
  onSubmit,
  autoFocus,
}: {
  label: string;
  /** Shown above the field, so the text describes what is there. */
  preview?: string;
  text: string;
  onChange: (text: string) => void;
  /** Ctrl/Cmd+Enter; Enter alone is a line break. */
  onSubmit: () => void;
  autoFocus?: boolean;
}) {
  const t = useT(chat);
  const ids = useId();
  const count = altTextLength(text);
  const tooLong = count > ALT_TEXT_MAX;
  return (
    <>
      {preview ? <img className="lr-alt-preview" src={preview} alt="" /> : null}
      <label htmlFor={`${ids}-text`}>{label}</label>
      <p id={`${ids}-hint`} className="text-lr-muted">
        {t("altText.hint")}
      </p>
      <Textarea
        id={`${ids}-text`}
        value={text}
        rows={4}
        autoFocus={autoFocus}
        invalid={tooLong}
        aria-describedby={`${ids}-hint ${ids}-count`}
        onChange={(event) => onChange(withoutControls(event.target.value))}
        onKeyDown={(event) => {
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            onSubmit();
          }
        }}
      />
      <p
        id={`${ids}-count`}
        className={tooLong ? "lr-alt-count is-over" : "lr-alt-count"}
        aria-live={tooLong ? "polite" : "off"}
      >
        {tooLong
          ? t("altText.tooLong", { max: String(ALT_TEXT_MAX) })
          : t("altText.count", {
              count: String(count),
              max: String(ALT_TEXT_MAX),
            })}
      </p>
    </>
  );
}
