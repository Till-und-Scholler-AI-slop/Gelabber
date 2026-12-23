// The notes of the whiteboard as elements over the canvas that draws them:
// a stop for the keyboard and screen readers on each, and the field a note
// is written in.

import { memo, useLayoutEffect, useRef, type KeyboardEvent } from "react";

import { Textarea } from "../components/ui/Textarea.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { MAX_TEXT, type BoardColor } from "./elements.ts";
import { COLOR_TOKENS } from "./paint.ts";
import { noteStopId } from "./toolset.ts";

/** One note, `label` as a screen reader says it. */
export const NoteStop = memo(function NoteStop({
  id,
  label,
  x,
  y,
  height,
  own,
  onFocus,
  onKeyDown,
  onDone,
}: {
  id: string;
  label: string;
  x: number;
  y: number;
  height: number;
  own: boolean;
  onFocus: (id: string) => void;
  onKeyDown: (id: string, event: KeyboardEvent<HTMLElement>) => void;
  /** An arrow key was let go, or the focus went. */
  onDone: () => void;
}) {
  return (
    <div
      id={noteStopId(id)}
      role="note"
      tabIndex={0}
      aria-label={label}
      aria-keyshortcuts={own ? "Enter Delete" : undefined}
      className="whiteboard-note"
      style={{ left: x, top: y, height }}
      onFocus={(event) => {
        if (event.currentTarget.matches(":focus-visible")) onFocus(id);
      }}
      onKeyDown={own ? (event) => onKeyDown(id, event) : undefined}
      onKeyUp={own ? onDone : undefined}
      onBlur={own ? onDone : undefined}
    />
  );
});

export type NoteDraft = {
  /** `null`: a new note. */
  id: string | null;
  color: BoardColor;
  x: number;
  y: number;
  text: string;
};

export function NoteField({
  draft,
  onEnd,
}: {
  draft: NoteDraft;
  /** `keyboard`: ended with a key, so the focus has to go somewhere. */
  onEnd: (text: string, keyboard: boolean) => void;
}) {
  const t = useT(servers);
  const field = useRef<HTMLTextAreaElement>(null);
  const ended = useRef(false);
  const end = (keyboard: boolean) => {
    if (ended.current) return;
    ended.current = true;
    onEnd(field.current!.value, keyboard);
  };
  const grow = () => {
    const element = field.current!;
    element.style.height = "0";
    element.style.height = `${element.scrollHeight}px`;
  };
  useLayoutEffect(() => {
    grow();
    field.current!.focus({ preventScroll: true });
    field.current!.select();
  }, []);
  return (
    <div
      className="whiteboard-note is-written"
      style={{
        left: draft.x,
        top: draft.y,
        borderLeftColor: `var(${COLOR_TOKENS[draft.color]})`,
      }}
      onPointerDown={(event) => event.stopPropagation()}
    >
      <Textarea
        bare
        ref={field}
        aria-label={t("whiteboard.noteText")}
        defaultValue={draft.text}
        maxLength={MAX_TEXT}
        onInput={grow}
        onBlur={() => end(false)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          const ends =
            event.key === "Escape" ||
            (event.key === "Enter" && (event.ctrlKey || event.metaKey));
          if (!ends) return;
          event.preventDefault();
          end(true);
        }}
      />
    </div>
  );
}
