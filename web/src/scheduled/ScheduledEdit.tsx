// A scheduled message's text as a field in its row: the same suggestions,
// limit and keys as editing a message.

import { useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { fieldMessage } from "../auth/rules.ts";
import { DraftField } from "../components/DraftField.tsx";
import { useMentions, useNamed } from "../components/mentionContext.ts";
import { useServerEmoji } from "../components/serverEmojiContext.ts";
import { Button } from "../components/ui/Button.tsx";
import {
  useEmojiConversion,
  useWhenReady,
} from "../components/useEmojiConversion.ts";
import { useSuggestions } from "../components/useSuggestions.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { fromWire, namesIn, withTokens } from "../messages/mentions.ts";
import { normaliseContent, validateContent } from "../messages/rules.ts";
import type { Scheduled } from "./api.ts";
// The field's look. The page under the dialog may not have loaded it.
import "../components/chat.css";

export function ScheduledEdit({
  message,
  busy,
  onDirty,
  onCancel,
  onSave,
}: {
  message: Scheduled;
  busy: boolean;
  onDirty: (dirty: boolean) => void;
  onCancel: () => void;
  /** With the text as it is sent. */
  onSave: (content: string) => Promise<void>;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const { members, roles, channels } = useMentions();
  const serverEmoji = useServerEmoji();
  const input = useRef<HTMLTextAreaElement>(null);
  const [draft, setDraft] = useState(() =>
    fromWire(message.content, members, roles, channels, serverEmoji),
  );
  const change = (text: string) => {
    setDraft(text);
    onDirty(true);
  };
  const suggestions = useSuggestions(draft, (text, caret) => {
    // At once, as in the composer.
    flushSync(() => change(text));
    input.current?.setSelectionRange(caret, caret);
  });
  const emojiCodes = useEmojiConversion(draft, serverEmoji);
  const picked = useMemo(
    () =>
      new Map([
        ...namesIn(message.content, members, roles, channels),
        ...suggestions.picked,
      ]),
    [message.content, members, roles, channels, suggestions.picked],
  );
  const named = useNamed(draft, picked);
  const wire = emojiCodes.convert(withTokens(draft, named));
  const error =
    normaliseContent(draft) === "" && message.attachments.length > 0
      ? null
      : validateContent(wire);
  const save = useWhenReady(
    emojiCodes.ready,
    draft,
    () => void onSave(normaliseContent(wire)),
  );
  const submit = () => {
    if (!error && !busy) save();
  };
  useEffect(() => {
    const field = input.current;
    field?.focus();
    field?.setSelectionRange(field.value.length, field.value.length);
  }, []);
  useEffect(() => () => onDirty(false), [onDirty]);
  return (
    <>
      <form
        className="lr-message-edit"
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        {suggestions.list}
        <DraftField
          ref={input}
          rows={2}
          value={draft}
          named={named}
          readOnly={busy}
          invalid={Boolean(error)}
          aria-label={t("row.editLabel")}
          {...suggestions.fieldProps}
          onChange={(event) => {
            change(event.target.value);
            suggestions.track(event.target);
          }}
          onKeyDown={(event) => {
            if (suggestions.onKeyDown(event)) return;
            if (event.key === "Escape") {
              // The field's, not the dialog's.
              event.preventDefault();
              event.stopPropagation();
              onCancel();
            }
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              submit();
            }
          }}
        />
        {error ? (
          <p className="scheduled-error">{fieldMessage("content", error)}</p>
        ) : null}
        <div className="scheduled-actions">
          <Button
            type="submit"
            size="sm"
            variant="primary"
            pending={busy}
            disabled={Boolean(error)}
          >
            {tc("save")}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={onCancel}>
            {tc("cancel")}
          </Button>
        </div>
      </form>
      {suggestions.dialog}
    </>
  );
}
