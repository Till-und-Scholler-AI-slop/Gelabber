// The suggestions of the composer and the edit field: `@…` for a mention
// (issue #241) and `@time` for a time, `#…` for a channel (GEL-338), `:…`
// for an emoji by name (GEL-344).
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { channelAt, channelSuggestions } from "../messages/channelLinks.ts";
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
import { ClockIcon, HashIcon, SpeakerIcon } from "./Icons.tsx";
import { useMentions } from "./mentionContext.ts";
import { RoleDot } from "./RoleDot.tsx";
import { TimeDialog } from "./TimeDialog.tsx";

type Option = {
  key: string;
  /** What takes the place of the typed text, a space behind it; null for a
   * time, which its dialog asks for. */
  inserts: string | null;
  row: ReactNode;
  onPick?: () => void;
};

/** One character that opens the list, for what is typed after it now. */
type Trigger = { typed: Typed; label: string; options: Option[] };

/** How many rows the list shows. */
const ROWS_MAX = 8;

/** What opens the time dialog after the `@`, by language. */
const TIME_WORDS = { de: ["zeit", "time"], en: ["time"] };

/** The triggers, one line each: the first with something typed at `caret`
 * has the list. */
function useTrigger(
  draft: string,
  caret: number | null,
  onMention: (name: string, id: string) => void,
): Trigger | null {
  const mention = useMentionTrigger(draft, caret, onMention);
  const channel = useChannelTrigger(draft, caret, onMention);
  const emoji = useEmojiTrigger(draft, caret);
  return mention ?? channel ?? emoji;
}

function useMentionTrigger(
  draft: string,
  caret: number | null,
  onMention: (name: string, id: string) => void,
): Trigger | null {
  const t = useT(chat);
  const locale = useCurrentLocale();
  const { mentionable, roles, me, keywords } = useMentions();
  const typed = caret === null ? null : mentionAt(draft, caret);
  if (!typed) return null;
  const query = typed.query.toLowerCase();
  const asksTime =
    query !== "" && TIME_WORDS[locale].some((word) => word.startsWith(query));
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
  const options = mentionSuggestions(typed.query, mentionable, {
    me,
    keywords,
    roles,
    limit: asksTime ? ROWS_MAX - 1 : ROWS_MAX,
  }).map(option);
  if (asksTime)
    options.push({
      key: "time",
      inserts: null,
      row: (
        <>
          <ClockIcon size={14} />
          <span>{t("time.insert")}</span>
        </>
      ),
    });
  return { typed, label: t("mention.listLabel"), options };
}

function useChannelTrigger(
  draft: string,
  caret: number | null,
  onPick: (name: string, id: string) => void,
): Trigger | null {
  const t = useT(chat);
  const { channels } = useMentions();
  const typed =
    caret === null || channels.length === 0 ? null : channelAt(draft, caret);
  if (!typed) return null;
  return {
    typed,
    label: t("channel.listLabel"),
    options: channelSuggestions(typed.query, channels).map((channel) => {
      const Icon = channel.kind === "voice" ? SpeakerIcon : HashIcon;
      return {
        key: channel.id,
        inserts: `#${channel.name}`,
        row: (
          <>
            <Icon size={14} />
            <span>{channel.name}</span>
            {channel.category ? <small>{channel.category}</small> : null}
          </>
        ),
        onPick: () => onPick(`#${channel.name}`, channel.id),
      };
    }),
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
  // Who was picked for a name, and which channel for a `#name`: `toWire`
  // sends that one even where two share the name.
  const [picked, setPicked] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  // Where the time goes that the dialog asks for.
  const [askingTime, setAskingTime] = useState<Typed | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  // Once the dialog is gone, writing goes on where it was.
  useEffect(() => {
    if (!askingTime) return;
    const input = field.current;
    return () => input?.focus();
  }, [askingTime]);
  const listId = useId();
  const trigger = useTrigger(draft, caret, (name, id) =>
    setPicked((was) => new Map(was).set(name, id)),
  );
  const key = trigger ? `${trigger.typed.start}:${trigger.typed.query}` : null;
  const options = trigger && key !== dismissed ? trigger.options : [];
  const open = options.length > 0;
  const current = Math.min(active, options.length - 1);

  const insert = (typed: Typed, text: string) => {
    const next = replaceTyped(draft, typed, text);
    setDraft(next.text, next.caret);
    setCaret(next.caret);
    setActive(0);
  };
  const pick = (option: Option) => {
    if (!trigger) return;
    option.onPick?.();
    if (option.inserts !== null) return insert(trigger.typed, option.inserts);
    // Cancelled, the list does not open again for the same text.
    setDismissed(key);
    setAskingTime(trigger.typed);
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
    field.current = input;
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
          // Not on enter: a list that opens under a resting pointer sends that.
          onPointerMove={() => setActive(index)}
        >
          {option.row}
        </li>
      ))}
    </ul>
  ) : null;

  /** Goes outside the field's form: it has one of its own. */
  const dialog = askingTime ? (
    <TimeDialog
      onInsert={(token) => {
        setAskingTime(null);
        insert(askingTime, token);
      }}
      onClose={() => setAskingTime(null)}
    />
  ) : null;

  return { fieldProps, onKeyDown, list, dialog, track, picked };
}
