// The suggestions of the composer and the edit field: `@…` for a mention
// (issue #241), `:…` for an emoji by name (GEL-344).
import {
  useId,
  useMemo,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { emojiAt, searchEmoji, useEmojiIndex } from "../messages/emojiCodes.ts";
import { skinIn, useEmojiTone } from "../messages/emojiTone.ts";
import {
  emojiByUse,
  recordEmojiUse,
  useEmojiUsage,
  type EmojiUsage,
} from "../messages/emojiUsage.ts";
import {
  mentionAt,
  mentionSuggestions,
  type Suggestion,
} from "../messages/mentions.ts";
import { replaceTyped, type Typed } from "../messages/typed.ts";
import { useMissingEmoji } from "./emojiSupport.ts";
import { useMentions } from "./mentionContext.ts";
import { RoleDot } from "./RoleDot.tsx";

type Option = {
  key: string;
  /** What takes the place of the typed text, a space behind it. */
  inserts: string;
  row: ReactNode;
  onPick?: () => void;
};

/** One character that opens the list, for what is typed after it now. */
type Trigger = { typed: Typed; label: string; options: Option[] };

/** The triggers, one line each: the first with something typed at `caret`
 * has the list. */
function useTrigger(
  draft: string,
  caret: number | null,
  onMention: (name: string, id: string) => void,
): Trigger | null {
  const mention = useMentionTrigger(draft, caret, onMention);
  const emoji = useEmojiTrigger(draft, caret);
  return mention ?? emoji;
}

function useMentionTrigger(
  draft: string,
  caret: number | null,
  onMention: (name: string, id: string) => void,
): Trigger | null {
  const t = useT(chat);
  const { mentionable, roles, me, keywords } = useMentions();
  const typed = caret === null ? null : mentionAt(draft, caret);
  if (!typed) return null;
  const option = (suggestion: Suggestion): Option => {
    switch (suggestion.kind) {
      case "user":
      case "role": {
        const { id, name } = suggestion;
        return {
          key: id,
          inserts: `@${name}`,
          row: (
            <>
              {suggestion.kind === "role" ? (
                <RoleDot color={suggestion.color} />
              ) : null}
              <span>@{name}</span>
            </>
          ),
          onPick: () => onMention(name, id),
        };
      }
      case "everyone":
      case "here":
        return {
          key: suggestion.kind,
          inserts: `@${suggestion.kind}`,
          row: (
            <>
              <span>@{suggestion.kind}</span>
              <small>{t(`mention.${suggestion.kind}`)}</small>
            </>
          ),
        };
    }
  };
  return {
    typed,
    label: t("mention.listLabel"),
    options: mentionSuggestions(typed.query, mentionable, {
      me,
      keywords,
      roles,
    }).map(option),
  };
}

const NO_USAGE: EmojiUsage = {};

function useEmojiTrigger(draft: string, caret: number | null): Trigger | null {
  const t = useT(chat);
  const locale = useCurrentLocale();
  const typed = caret === null ? null : emojiAt(draft, caret);
  const query = typed?.query;
  const { index } = useEmojiIndex(typed !== null);
  const tone = useEmojiTone((state) => state.tone);
  const usage = useEmojiUsage((state) => (typed ? state.usage : NO_USAGE));
  const missing = useMissingEmoji(index?.all ?? null, index?.version ?? "");
  const found = useMemo(
    () =>
      index && query !== undefined
        ? searchEmoji(index, query, emojiByUse(usage), missing)
        : [],
    [index, query, usage, missing],
  );
  if (!typed) return null;
  return {
    typed,
    label: t("emojiSuggestions.listLabel"),
    options: found.map((entry) => {
      const emoji = skinIn(entry.skins, tone, missing)?.emoji ?? entry.emoji;
      return {
        key: entry.emoji,
        inserts: emoji,
        row: (
          <>
            <span className="lr-mention-emoji" aria-hidden="true">
              {emoji}
            </span>
            <span>{entry.label[locale]}</span>
          </>
        ),
        onPick: () => recordEmojiUse(emoji, "insert"),
      };
    }),
  };
}

/** The suggestions for what is typed at the caret of a field. */
export function useSuggestions(
  draft: string,
  setDraft: (text: string, caret: number) => void,
) {
  const [caret, setCaret] = useState<number | null>(null);
  const [active, setActive] = useState(0);
  // Escape closes the list until what it was shown for changes.
  const [dismissed, setDismissed] = useState<string | null>(null);
  // Who was picked for a name: `toWire` sends that person or role even
  // where two share the name.
  const [picked, setPicked] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const listId = useId();
  const trigger = useTrigger(draft, caret, (name, id) =>
    setPicked((was) => new Map(was).set(name, id)),
  );
  const key = trigger ? `${trigger.typed.start}:${trigger.typed.query}` : null;
  const options = trigger && key !== dismissed ? trigger.options : [];
  const open = options.length > 0;
  const current = Math.min(active, options.length - 1);

  const pick = (option: Option) => {
    if (!trigger) return;
    const next = replaceTyped(draft, trigger.typed, option.inserts);
    option.onPick?.();
    setDraft(next.text, next.caret);
    setCaret(next.caret);
    setActive(0);
  };

  /** True when the key was the list's. */
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (!open || event.nativeEvent.isComposing) return false;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActive((current + step + options.length) % options.length);
      return true;
    }
    if ((event.key === "Enter" && !event.shiftKey) || event.key === "Tab") {
      event.preventDefault();
      pick(options[current]);
      return true;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      setDismissed(key);
      return true;
    }
    return false;
  };

  const track = (input: HTMLTextAreaElement) => {
    setCaret(
      input.selectionStart === input.selectionEnd ? input.selectionStart : null,
    );
    setActive(0);
  };

  const optionId = (index: number) => `${listId}-${index}`;
  const fieldProps = {
    role: "combobox",
    "aria-autocomplete": "list" as const,
    "aria-expanded": open,
    "aria-controls": open ? listId : undefined,
    "aria-activedescendant": open ? optionId(current) : undefined,
    onSelect: (event: { currentTarget: HTMLTextAreaElement }) =>
      track(event.currentTarget),
    onBlur: () => setCaret(null),
  };

  const list = open ? (
    <ul
      id={listId}
      role="listbox"
      className="lr-mention-list"
      aria-label={trigger?.label}
    >
      {options.map((option, index) => (
        <li
          key={option.key}
          id={optionId(index)}
          role="option"
          aria-selected={index === current}
          className={index === current ? "is-active" : undefined}
          // Before the field's blur, which would close the list.
          onPointerDown={(event) => {
            event.preventDefault();
            pick(option);
          }}
          onPointerEnter={() => setActive(index)}
        >
          {option.row}
        </li>
      ))}
    </ul>
  ) : null;

  return { fieldProps, onKeyDown, list, track, picked };
}
