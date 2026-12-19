import { useRef, useState, type KeyboardEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { emoji as catalog } from "../i18n/catalogs/emoji.ts";
import {
  chooseEmojiTone,
  SKIN_TONES,
  useEmojiTone,
  type SkinTone,
} from "../messages/emojiTone.ts";
import { dialogFocusWhen } from "./dialogFocus.ts";
import { Popover } from "./ui/Popover.tsx";

const HANDS = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"] as const;
const NAMES = [
  "tone.default",
  "tone.light",
  "tone.mediumLight",
  "tone.medium",
  "tone.mediumDark",
  "tone.dark",
] as const;

/** The picker's skin tone: a hand in the chosen one, which opens all six. */
export function EmojiToneButton() {
  const t = useT(catalog);
  const tone = useEmojiTone((state) => state.tone);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const label = t("picker.tone");
  const choose = (next: SkinTone) => {
    chooseEmojiTone(next);
    setOpen(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const next = {
      ArrowLeft: event.currentTarget.previousElementSibling,
      ArrowRight: event.currentTarget.nextElementSibling,
    }[event.key];
    if (!(next instanceof HTMLElement)) return;
    event.preventDefault();
    next.focus();
  };
  return (
    <>
      <button
        ref={button}
        type="button"
        className="lr-emoji-tone"
        aria-label={`${label}: ${t(NAMES[tone])}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={label}
        onClick={() => setOpen(!open)}
      >
        <span aria-hidden="true">{HANDS[tone]}</span>
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        placement="bottom-end"
      >
        <div className="lr-emoji-tones">
          {SKIN_TONES.map((option) => (
            <button
              key={option}
              type="button"
              className="lr-emoji-cell"
              aria-label={t(NAMES[option])}
              title={t(NAMES[option])}
              aria-pressed={option === tone}
              {...dialogFocusWhen(option === tone)}
              onClick={() => choose(option)}
              onKeyDown={onKeyDown}
            >
              <span aria-hidden="true">{HANDS[option]}</span>
            </button>
          ))}
        </div>
      </Popover>
    </>
  );
}
