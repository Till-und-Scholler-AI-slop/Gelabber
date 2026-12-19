// The bar of useFormatting.tsx and the button that opens it on a touch
// screen.
import {
  useLayoutEffect,
  useState,
  type ComponentType,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import {
  FORMATS,
  hasFormat,
  type Draft,
  type Format,
} from "../messages/formatting.ts";
import {
  BoldIcon,
  CodeIcon,
  FormatIcon,
  ItalicIcon,
  QuoteIcon,
  SpoilerIcon,
  StrikeIcon,
  UnderlineIcon,
} from "./Icons.tsx";
import { FORMAT_KEYS, isMac, keyNames } from "./shellShortcuts.ts";
import { useMediaQuery } from "./useMediaQuery.ts";

const ICONS: Record<Format, ComponentType<{ size?: number }>> = {
  bold: BoldIcon,
  italic: ItalicIcon,
  underline: UnderlineIcon,
  strike: StrikeIcon,
  spoiler: SpoilerIcon,
  code: CodeIcon,
  quote: QuoteIcon,
};

export function FormatToggle({
  open,
  onToggle,
}: {
  open: boolean;
  onToggle: () => void;
}) {
  const t = useT(chat);
  if (!useTouch()) return null;
  return (
    <button
      type="button"
      className="lr-composer-icon lr-format-toggle"
      aria-label={t("format.label")}
      title={t("format.label")}
      aria-expanded={open}
      onPointerDown={keepFocus}
      onClick={onToggle}
    >
      <FormatIcon size={18} />
    </button>
  );
}

const useTouch = () => useMediaQuery("(pointer: coarse)");

/** A press on the bar leaves the keyboard, and the selection, in the field. */
const keepFocus = (event: PointerEvent) => event.preventDefault();

/** One stop for Tab; the arrow keys move between the formats. */
export function FormatButtons({
  draft,
  onPick,
}: {
  draft: Draft | null;
  onPick: (format: Format) => void;
}) {
  const t = useT(chat);
  const { mod } = keyNames(isMac());
  const [stop, setStop] = useState(0);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const next = (stop + step + FORMATS.length) % FORMATS.length;
    setStop(next);
    const buttons = event.currentTarget.querySelectorAll("button");
    buttons[next]?.focus();
  };
  return (
    <div
      role="toolbar"
      aria-label={t("format.label")}
      className="lr-format-buttons"
      onKeyDown={onKeyDown}
      onPointerDown={keepFocus}
    >
      {FORMATS.map((format, n) => {
        const Icon = ICONS[format];
        const key = FORMAT_KEYS[format];
        const name = t(`format.${format}`);
        return (
          <button
            key={format}
            type="button"
            tabIndex={n === stop ? 0 : -1}
            aria-label={name}
            title={key ? `${name} (${mod}+${key})` : name}
            aria-pressed={draft !== null && hasFormat(draft, format)}
            onFocus={() => setStop(n)}
            onClick={() => onPick(format)}
          >
            <Icon size={16} />
          </button>
        );
      })}
    </div>
  );
}

/** The room between the bar and the line it stands above. */
const GAP = 6;

export function FloatingBar(props: FloatingProps) {
  return useTouch() ? null : <PlacedBar {...props} />;
}

type FloatingProps = {
  ref: RefObject<HTMLDivElement | null>;
  input: RefObject<HTMLTextAreaElement | null>;
  draft: Draft;
  onBlur: (event: { relatedTarget: EventTarget | null }) => void;
  children: ReactNode;
};

function PlacedBar({ ref, input, draft, onBlur, children }: FloatingProps) {
  useLayoutEffect(() => {
    const field = input.current;
    const element = ref.current;
    if (!field || !element) return;
    const place = () => {
      const at = caretPlace(field, draft.start);
      const room =
        (element.offsetParent?.clientWidth ?? 0) - element.offsetWidth;
      element.style.left = `${Math.max(0, Math.min(at.left, room))}px`;
      element.style.top = `${at.top - GAP - element.offsetHeight}px`;
    };
    place();
    const resize = new ResizeObserver(place);
    resize.observe(field);
    field.addEventListener("scroll", place);
    return () => {
      resize.disconnect();
      field.removeEventListener("scroll", place);
    };
  }, [input, ref, draft]);
  return (
    <div
      ref={ref}
      className="lr-format-float"
      onBlur={(event) => {
        if (event.relatedTarget !== input.current) onBlur(event);
      }}
    >
      {children}
    </div>
  );
}

/** Where the character at `index` stands, in the field's offset parent; the
 * field's own top edge while the character is scrolled out above it. A
 * textarea does not say: a copy of it, set alike, does. */
function caretPlace(field: HTMLTextAreaElement, index: number) {
  const copy = document.createElement("div");
  const style = getComputedStyle(field);
  for (const name of COPIED)
    copy.style.setProperty(name, style.getPropertyValue(name));
  copy.style.position = "absolute";
  copy.style.visibility = "hidden";
  copy.style.whiteSpace = "pre-wrap";
  copy.style.overflowWrap = "break-word";
  copy.style.width = `${field.clientWidth}px`;
  copy.textContent = field.value.slice(0, index);
  const caret = document.createElement("span");
  // With what follows, so the line breaks where the field's does.
  caret.textContent = field.value.slice(index) || ".";
  copy.append(caret);
  field.after(copy);
  const { offsetLeft, offsetTop } = caret;
  copy.remove();
  return {
    left: field.offsetLeft + offsetLeft,
    top: field.offsetTop + Math.max(0, offsetTop - field.scrollTop),
  };
}
const COPIED = [
  "box-sizing",
  "padding-top",
  "padding-right",
  "padding-bottom",
  "padding-left",
  "font-family",
  "font-size",
  "font-weight",
  "font-style",
  "font-feature-settings",
  "font-kerning",
  "font-variant-ligatures",
  "letter-spacing",
  "line-height",
  "tab-size",
  "text-align",
];
