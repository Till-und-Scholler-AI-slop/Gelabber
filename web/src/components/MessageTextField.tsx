// A field for a text that is written like a message, with the same
// suggestions, and kept somewhere else: the welcome text (GEL-156), the
// rules (GEL-160) and a channel's topic (GEL-186). Whom and what it can name
// comes from the MentionContext and ServerEmojiContext around it.

import {
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";

import type { FieldCode } from "../api/client.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import {
  emojiOfToday,
  fromWire,
  namesIn,
  withTokens,
  type Named,
} from "../messages/mentions.ts";
import { normaliseContent, validateContent } from "../messages/rules.ts";
import { DraftField } from "./DraftField.tsx";
import { useMentions, useNamed } from "./mentionContext.ts";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { useEmojiConversion, useWhenReady } from "./useEmojiConversion.ts";
import { useSuggestions } from "./useSuggestions.tsx";
// The field's look: the page may not have loaded it.
import "./chat.css";

export type MessageText = {
  /** What was typed; `null` follows the saved text. */
  typed: string | null;
  setTyped: (
    next: string | null | ((typed: string | null) => string | null),
  ) => void;
  /** What the field shows. */
  draft: string;
  named: readonly Named[];
  /** What is sent; empty for no text. */
  wire: string;
  max: number;
  /** Why `wire` cannot be sent. An empty one can. */
  code: FieldCode | null;
  dirty: boolean;
  /** Tells the form around that it was edited. */
  changed: () => void;
  input: RefObject<HTMLTextAreaElement | null>;
  suggestions: ReturnType<typeof useSuggestions>;
  /** False while the names of emoji are loading that `wire` still has as
   * typed. */
  ready: boolean;
};

/** The state of a {@link MessageTextField} over `saved`, a text in wire
 * form, empty for none. `suggestions.dialog` goes outside the form. */
export function useMessageText(
  saved: string,
  max: number,
  onChange: () => void,
): MessageText {
  const { members, roles, channels } = useMentions();
  const emoji = useServerEmoji();
  const [typed, setTyped] = useState<string | null>(null);
  const draft = typed ?? fromWire(saved, members, roles, channels, emoji);
  const input = useRef<HTMLTextAreaElement>(null);
  const suggestions = useSuggestions(draft, (text, caret) => {
    // At once, as in the composer.
    flushSync(() => {
      setTyped(text);
      onChange();
    });
    input.current?.setSelectionRange(caret, caret);
  });
  const { ready, convert } = useEmojiConversion(draft, emoji);
  const picked = useMemo(
    () =>
      new Map([
        ...namesIn(saved, members, roles, channels),
        ...suggestions.picked,
      ]),
    [saved, members, roles, channels, suggestions.picked],
  );
  const named = useNamed(draft, picked);
  const wire = normaliseContent(convert(withTokens(draft, named)));
  return {
    typed,
    setTyped,
    draft,
    named,
    wire,
    max,
    code: wire === "" ? null : validateContent(wire, max),
    dirty: typed !== null && wire !== emojiOfToday(saved, emoji),
    changed: onChange,
    input,
    suggestions,
    ready,
  };
}

/** `run` once what `text` sends is known. */
export const useWhenTextReady = (text: MessageText, run: () => void) =>
  useWhenReady(text.ready, text.draft, run);

export function MessageTextField({
  text,
  label,
  hint,
  error,
  rows,
  bare = false,
}: {
  text: MessageText;
  label: string;
  hint?: string;
  error: string | undefined;
  rows: number;
  /** Without a box: the label stands in it, and how much was written shows
   * only near the end of what fits. */
  bare?: boolean;
}): ReactNode {
  const t = useT(serverSettings);
  const id = useId();
  const countId = useId();
  const { input, draft, named, wire, max, code, setTyped, suggestions } = text;
  const length = Array.from(wire).length;
  const counts = !bare || length >= max * 0.9;
  return (
    <FormField id={id} label={bare ? null : label} hint={hint} error={error}>
      <div className={`lr-message-edit${bare ? " is-bare" : ""}`}>
        {suggestions.list}
        <DraftField
          ref={input}
          id={id}
          rows={rows}
          value={draft}
          named={named}
          invalid={Boolean(error)}
          bare={bare}
          aria-label={bare ? label : undefined}
          placeholder={bare ? label : undefined}
          {...suggestions.fieldProps}
          aria-describedby={fieldDescription(id, {
            hint,
            error,
            extra: counts ? countId : undefined,
          })}
          onChange={(event) => {
            setTyped(event.target.value);
            text.changed();
            suggestions.track(event.target);
          }}
          onKeyDown={(event) => void suggestions.onKeyDown(event)}
        />
      </div>
      {counts ? (
        <p
          id={countId}
          className={code === "too_long" ? "ui-field-error" : "ui-hint"}
        >
          {t("serverText.count", {
            length: String(length),
            max: String(max),
          })}
        </p>
      ) : null}
    </FormField>
  );
}
