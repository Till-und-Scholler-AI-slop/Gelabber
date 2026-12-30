// "Über mich" (GEL-87), of the account's profile and of a server's (GEL-94):
// the text, how much of the limit it takes, and the emoji picker.

import { useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { BIO_MAX, profileTextLength } from "../auth/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { SmileIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { EmojiPickerLoader } from "./ReactionBar.tsx";
import { NO_SERVER_EMOJI, ServerEmojiContext } from "./serverEmojiContext.ts";
import { IconButton } from "./ui/IconButton.tsx";
import { Textarea } from "./ui/Textarea.tsx";
import "./bioField.css";

export function BioField({
  id,
  value,
  onChange,
  error,
  placeholder,
  placed = false,
}: {
  id: string;
  value: string;
  onChange: (value: string) => void;
  error?: string | undefined;
  placeholder?: string | undefined;
  /** In place on the profile card: as tall as its text, the count only once
   * it matters. */
  placed?: boolean;
}) {
  const t = useT(settings);
  const tChat = useT(chat);
  const countId = useId();
  const input = useRef<HTMLTextAreaElement>(null);
  const [picking, setPicking] = useState(false);
  const length = profileTextLength(value);
  // At the caret, as in the composer; with Shift the picker stays open.
  const insert = (emoji: string, keepOpen: boolean) => {
    if (!keepOpen) setPicking(false);
    recordEmojiUse(emoji, "insert");
    const field = input.current;
    const start = field?.selectionStart ?? value.length;
    const end = field?.selectionEnd ?? value.length;
    onChange(value.slice(0, start) + emoji + value.slice(end));
    requestAnimationFrame(() => {
      if (!keepOpen) field?.focus();
      field?.setSelectionRange(start + emoji.length, start + emoji.length);
    });
  };
  return (
    <div
      className={placed ? "ui-form-field bio-field--placed" : "ui-form-field"}
    >
      <label htmlFor={id} className="ui-label">
        {t("card.bio")}
      </label>
      {/* No `maxLength`: pasting a longer text and trimming it must work,
          and the browser would count UTF-16 units before the API's trim.
          Over the limit the field is marked invalid right away instead. */}
      <Textarea
        ref={input}
        id={id}
        rows={placed ? 1 : 4}
        placeholder={placeholder}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        invalid={Boolean(error) || length > BIO_MAX}
        aria-describedby={[error ? `${id}-error` : null, countId]
          .filter(Boolean)
          .join(" ")}
        className={placed ? undefined : "resize-y"}
      />
      {error ? (
        <p id={`${id}-error`} className="ui-field-error">
          {error}
        </p>
      ) : null}
      <div className="bio-field__meta">
        <p
          id={countId}
          className={length > BIO_MAX ? "ui-field-error" : "ui-hint"}
          hidden={placed && length < BIO_MAX * 0.8}
        >
          {t("card.bio.count", {
            // Strings: counts stay unformatted.
            length: String(length),
            max: String(BIO_MAX),
          })}
        </p>
        <IconButton
          size="sm"
          label={tChat("composer.insertEmoji")}
          icon={<SmileIcon size={18} />}
          onClick={() => setPicking(true)}
        />
      </div>
      {/* Outside the form around: Enter in the picker's search would submit
          it. Only the standard emoji: every client shows them. */}
      {createPortal(
        <Modal
          open={picking}
          onClose={() => setPicking(false)}
          title={tChat("composer.insertEmoji")}
          wide
        >
          {picking ? (
            <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
              <EmojiPickerLoader onSelect={insert} />
            </ServerEmojiContext.Provider>
          ) : null}
        </Modal>,
        document.body,
      )}
    </div>
  );
}
