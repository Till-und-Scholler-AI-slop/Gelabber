// The whiteboard itself: two canvases, one for what stands on the board and
// one for what is just being drawn, with the notes' keyboard stops and the
// others' cursors over them, and the hands on it: pointers, wheel and keys
// (docs/native/ui-whiteboard.md §3).

import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useStore } from "zustand";

import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { pageZoom } from "../interface/zoom.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import type { ServerDetail } from "../servers/types.ts";
import { modalOpen, typingIn } from "../voice/stage.ts";
import type { Board, Drawn } from "./board.ts";
import { Cursors } from "./Cursors.tsx";
import {
  noteText,
  type BoardColor,
  type Note,
  type Shape,
  type StrokeSize,
} from "./elements.ts";
import {
  boxAround,
  holds,
  moved,
  onBoard,
  panBy,
  reveal,
  scaleStep,
  showAll,
  splitStroke,
  toBoard,
  touches,
  zoomTo,
  NOTE,
  type Point,
  type Size,
  type View,
} from "./geometry.ts";
import { NoteField, NoteStop, type NoteDraft } from "./Notes.tsx";
import { Layout, lookOf, paint, type Look } from "./paint.ts";
import { ToolBar, ZoomBar } from "./Tools.tsx";
import {
  noteStopId,
  toolButtonId,
  toolFor,
  toolOf,
  type Tool,
} from "./toolset.ts";

/** Screen px: between two points of a stroke, around the eraser, and from
 * where a press is a drag. */
const POINT_GAP = 2;
const ERASER_REACH = 8;
const DRAG_START = 4;
const DOUBLE_TAP_MS = 500;
/** An arrow key moves a note this far, in board units. */
const NUDGE = 10;
const NUDGE_FAR = 50;
const NUDGES: Partial<Record<string, Point>> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
};

type DrawnNote = Drawn & { shape: Note };
const isNote = (element: Drawn): element is DrawnNote =>
  element.shape.kind === "note";

/** What the pressed pointer does. Points are places on the board, except
 * `at` of `pan`, which is one in the view. */
type Gesture =
  | { kind: "pan"; at: Point }
  | { kind: "pinch" }
  | { kind: "pen"; points: number[] }
  | { kind: "rect" | "arrow"; from: Point }
  | { kind: "eraser"; at: Point; gone: Drawn[] }
  | { kind: "note"; note: DrawnNote; from: Point; dragging: boolean }
  | { kind: "place"; at: Point };

/** The board on the page, in CSS px: `density` pixels of the screen each,
 * and `covered` of its height under the bars. */
type Area = Size & { density: number; covered: number };
type Skin = { look: Look; layout: Layout };
/** An own note on its way to a new place, by how far. */
type Shift = Point & { id: string };

const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
const middleOf = (a: Point, b: Point): Point => ({
  x: (a.x + b.x) / 2,
  y: (a.y + b.y) / 2,
});

function boxShape(
  kind: "rect" | "arrow",
  from: Point,
  to: Point,
  look: { color: BoardColor; size: StrokeSize },
): Shape {
  return kind === "arrow"
    ? { kind, data: { ...look, ...from, x2: to.x, y2: to.y } }
    : {
        kind,
        data: {
          ...look,
          x: Math.min(from.x, to.x),
          y: Math.min(from.y, to.y),
          w: Math.max(1, Math.abs(to.x - from.x)),
          h: Math.max(1, Math.abs(to.y - from.y)),
        },
      };
}

/** The theme's look, read again when it changes or its font is there. */
function useSkin(host: HTMLElement | null): Skin | null {
  const [skin, setSkin] = useState<Skin | null>(null);
  useLayoutEffect(() => {
    if (!host) return;
    const read = () => {
      const look = lookOf(host);
      setSkin({ look, layout: new Layout(look.font) });
    };
    read();
    const observer = new MutationObserver(read);
    observer.observe(document.documentElement, { attributes: true });
    document.fonts.addEventListener("loadingdone", read);
    return () => {
      observer.disconnect();
      document.fonts.removeEventListener("loadingdone", read);
    };
  }, [host]);
  return skin;
}

function useArea(
  host: HTMLElement | null,
  bars: HTMLElement | null,
): Area | null {
  const [area, setArea] = useState<Area | null>(null);
  useLayoutEffect(() => {
    if (!host || !bars) return;
    const measure = () =>
      setArea({
        width: host.clientWidth,
        height: host.clientHeight,
        density: window.devicePixelRatio * pageZoom(host),
        covered: bars.offsetHeight,
      });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(host);
    observer.observe(bars);
    // Another screen, or the browser's own zoom.
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [host, bars]);
  return area;
}

export function Surface({
  board,
  server,
  me,
  manages,
  readOnly,
}: {
  board: Board;
  server: ServerDetail;
  me: string;
  /** Holds `manage_server`: erases what others drew. */
  manages: boolean;
  /** Why the user cannot draw. */
  readOnly: string | null;
}) {
  const t = useT(servers);
  const { elements, full, canUndo, partial } = useStore(board.view);
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const [bars, setBars] = useState<HTMLDivElement | null>(null);
  const area = useArea(host, bars);
  const skin = useSkin(host);
  const [view, setView] = useState<View | null>(null);
  // While the board is still coming, the view takes in all that came, until
  // someone lays a hand on it.
  const [follows, setFollows] = useState(true);
  const [fitted, setFitted] = useState<readonly Drawn[] | null>(null);
  const scale = view?.scale ?? 1;
  // Looking at a board everyone keeps leaves nothing on it by accident.
  const [picked, setPicked] = useState<Tool>("move");
  const [color, setColor] = useState<BoardColor>("text");
  const [size, setSize] = useState<StrokeSize>("m");
  const [shift, setShift] = useState<Shift | null>(null);
  const [writing, setWriting] = useState<NoteDraft | null>(null);
  const [spaceHeld, setSpaceHeld] = useState(false);
  const main = useRef<HTMLCanvasElement>(null);
  const draft = useRef<HTMLCanvasElement>(null);
  const drawing = useRef<Shape | null>(null);
  const gesture = useRef<Gesture | null>(null);
  const fingers = useRef(new Map<number, Point>());
  const lastTap = useRef<{ id: string; at: number } | null>(null);
  const focusNext = useRef<string | null>(null);

  const tool: Tool =
    readOnly || (full && toolOf(picked).draws) ? "move" : picked;
  const mayChange = (element: Drawn) => !readOnly && element.author_id === me;
  const notes = useMemo(() => elements.filter(isNote), [elements]);
  const shifted = shift && notes.find(({ id }) => id === shift.id);
  const hidden = writing?.id ?? shifted?.id;

  /** The board over the bars. */
  const free = (): Size => ({
    width: area!.width,
    height: area!.height - area!.covered,
  });
  const everything = () => {
    const box = boxAround(
      elements.map(({ shape }) => skin!.layout.boxOf(shape)),
    );
    return showAll(box, box ? free() : area!);
  };
  if (area && skin && (!view || (follows && fitted !== elements))) {
    setView(everything());
    setFitted(elements);
    if (!partial) setFollows(false);
  }
  /** The view someone chose themselves. */
  const lookAt = (next: (was: View) => View) => {
    setFollows(false);
    setView((was) => next(was!));
  };

  const paintDraft = () => {
    if (!draft.current || !area || !skin || !view) return;
    const shape = drawing.current ?? (shifted && moved(shifted.shape, shift));
    paint(draft.current, shape ? [shape] : [], {
      view,
      size: area,
      density: area.density,
      ...skin,
    });
  };
  useLayoutEffect(() => {
    if (!main.current || !area || !skin || !view) return;
    const shown = elements.filter(({ id }) => id !== hidden);
    paint(
      main.current,
      shown.map(({ shape }) => shape),
      { view, size: area, density: area.density, ...skin },
    );
  }, [elements, hidden, area, skin, view]);
  useLayoutEffect(paintDraft);

  // Focus moves once its target is rendered: a note or a tool button.
  useEffect(() => {
    if (!focusNext.current) return;
    const target = document.getElementById(focusNext.current);
    if (!target) return;
    focusNext.current = null;
    target.focus({ preventScroll: true });
  });

  const { members } = server;
  const names = useMemo(
    () => new Map(members.map((member) => [member.user_id, member.name])),
    [members],
  );
  const shownPerson = useShownPerson();
  const nameOf = (id: string) => {
    const name = names.get(id);
    return name === undefined ? null : shownPerson({ id, name }).name;
  };
  const labelOf = (note: DrawnNote) => {
    const name = nameOf(note.author_id);
    const { text } = note.shape.data;
    return name === null
      ? t("whiteboard.noteUnknown", { text })
      : t("whiteboard.note", { name, text });
  };

  const place = (event: { clientX: number; clientY: number }): Point => {
    const rect = host!.getBoundingClientRect();
    const zoom = pageZoom(host!);
    return {
      x: (event.clientX - rect.left) / zoom,
      y: (event.clientY - rect.top) / zoom,
    };
  };
  const noteAt = (at: Point) =>
    notes.findLast(
      (note) => mayChange(note) && holds(skin!.layout.boxOf(note.shape), at),
    );

  const writeNote = (note: DrawnNote) =>
    setWriting({ id: note.id, ...note.shape.data });
  const newNote = (at: Point) => {
    setFollows(false);
    setWriting({ id: null, color, ...onBoard(at), text: "" });
  };
  const newNoteInMiddle = () => {
    const middle = toBoard(view!, {
      x: area!.width / 2,
      y: area!.height / 2,
    });
    newNote({
      x: middle.x - NOTE.width / 2,
      y: middle.y - NOTE.block - NOTE.line / 2,
    });
  };
  const endWriting = (typed: string, keyboard: boolean) => {
    if (!writing) return;
    const { id, color, x, y } = writing;
    const text = noteText(typed);
    const note: Note = { kind: "note", data: { color, x, y, text } };
    let stop = toolButtonId("note");
    if (id === null) {
      if (text) stop = noteStopId(board.add([note])[0]);
    } else if (text) {
      if (text !== writing.text) board.change(id, note);
      stop = noteStopId(id);
    } else {
      const gone = board.erase(id);
      if (gone) board.erased([gone]);
    }
    if (keyboard) focusNext.current = stop;
    setWriting(null);
  };
  const endShift = () => {
    if (shift && shifted) board.change(shifted.id, moved(shifted.shape, shift));
    setShift(null);
  };

  const eraseTo = (erasing: Gesture & { kind: "eraser" }, to: Point) => {
    for (const element of elements) {
      const { id, shape } = element;
      if (
        (manages || element.author_id === me) &&
        !erasing.gone.some((gone) => gone.id === id) &&
        touches(
          shape,
          skin!.layout.boxOf(shape),
          erasing.at,
          to,
          ERASER_REACH / view!.scale,
        )
      ) {
        const gone = board.erase(id);
        if (gone) erasing.gone.push(gone);
      }
    }
    erasing.at = to;
  };

  const startGesture = (event: ReactPointerEvent, at: Point): Gesture => {
    if (event.button === 1 || spaceHeld) return { kind: "pan", at };
    const from = onBoard(toBoard(view!, at));
    switch (tool) {
      case "move": {
        const note = noteAt(from);
        return note
          ? { kind: "note", note, from, dragging: false }
          : { kind: "pan", at };
      }
      case "note":
        return { kind: "place", at: from };
      case "pen":
        return { kind: "pen", points: [from.x, from.y] };
      case "rect":
      case "arrow":
        return { kind: tool, from };
      case "eraser": {
        const erasing = { kind: "eraser" as const, at: from, gone: [] };
        eraseTo(erasing, from);
        return erasing;
      }
    }
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    if (!view || !skin || event.button > 1) return;
    // The press beside a note that is being written ends it, no more.
    if (writing) return;
    const at = place(event);
    if (event.pointerType === "touch") {
      fingers.current.set(event.pointerId, at);
      if (fingers.current.size === 2) {
        dropGesture();
        gesture.current = { kind: "pinch" };
      }
    }
    if (gesture.current) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    gesture.current = startGesture(event, at);
    if (gesture.current.kind === "pen") showDraft();
  };

  /** Draws the stroke under the pointer, or what `to` makes of the shape. */
  const showDraft = (to?: Point) => {
    const now = gesture.current;
    const look = { color, size };
    if (now?.kind === "pen")
      drawing.current = { kind: "pen", data: { ...look, points: now.points } };
    else if ((now?.kind === "rect" || now?.kind === "arrow") && to)
      drawing.current = boxShape(now.kind, now.from, to, look);
    else drawing.current = null;
    paintDraft();
  };

  const onPointerMove = (event: ReactPointerEvent) => {
    if (!view || !skin) return;
    const at = place(event);
    const to = onBoard(toBoard(view, at));
    board.point(to);
    const now = gesture.current;
    if (fingers.current.has(event.pointerId)) {
      const before = [...fingers.current.values()];
      fingers.current.set(event.pointerId, at);
      const after = [...fingers.current.values()];
      if (now?.kind === "pinch" && after.length === 2) {
        const [a, b] = before;
        const [c, d] = after;
        const spread = distance(c, d) / Math.max(1, distance(a, b));
        lookAt((was) =>
          zoomTo(was, was.scale * spread, middleOf(a, b), middleOf(c, d)),
        );
      }
    }
    switch (now?.kind) {
      case "pan":
        lookAt((was) => panBy(was, at.x - now.at.x, at.y - now.at.y));
        gesture.current = { kind: "pan", at };
        break;
      case "pen": {
        const { points } = now;
        const steps = event.nativeEvent.getCoalescedEvents();
        for (const step of steps.length > 0 ? steps : [event]) {
          const next = onBoard(toBoard(view, place(step)));
          const last = { x: points.at(-2)!, y: points.at(-1)! };
          if (distance(last, next) * view.scale >= POINT_GAP)
            points.push(next.x, next.y);
        }
        showDraft();
        break;
      }
      case "rect":
      case "arrow":
        showDraft(to);
        break;
      case "eraser":
        eraseTo(now, to);
        break;
      case "note":
        now.dragging ||= distance(now.from, to) * view.scale >= DRAG_START;
        if (now.dragging)
          setShift({
            id: now.note.id,
            x: to.x - now.from.x,
            y: to.y - now.from.y,
          });
        break;
    }
  };

  /** Ends what the pointer did without a new element of it. */
  const dropGesture = () => {
    const now = gesture.current;
    gesture.current = null;
    if (now?.kind === "eraser") board.erased(now.gone);
    if (now?.kind === "note") setShift(null);
    showDraft();
  };

  const tapNote = (note: DrawnNote, at: number) => {
    const last = lastTap.current;
    if (last?.id === note.id && at - last.at < DOUBLE_TAP_MS) {
      lastTap.current = null;
      writeNote(note);
      return;
    }
    lastTap.current = { id: note.id, at };
    document
      .getElementById(noteStopId(note.id))
      ?.focus({ preventScroll: true });
  };

  const onPointerUp = (event: ReactPointerEvent) => {
    fingers.current.delete(event.pointerId);
    const now = gesture.current;
    if (!now || !view) return;
    if (now.kind === "pinch") {
      // The finger left over does nothing until it lifts as well.
      if (fingers.current.size === 0) gesture.current = null;
      return;
    }
    const to = onBoard(toBoard(view, place(event)));
    switch (now.kind) {
      case "pen":
        board.add(
          splitStroke(now.points).map((points) => ({
            kind: "pen",
            data: { color, size, points },
          })),
        );
        break;
      case "rect":
      case "arrow":
        if (distance(now.from, to) * view.scale >= DRAG_START)
          board.add([boxShape(now.kind, now.from, to, { color, size })]);
        break;
      case "note":
        if (now.dragging) endShift();
        else tapNote(now.note, event.timeStamp);
        break;
      case "place": {
        const note = noteAt(now.at);
        if (note) tapNote(note, event.timeStamp);
        else newNote(now.at);
        break;
      }
    }
    dropGesture();
  };

  const zoomAround = (to: number) =>
    lookAt((was) =>
      zoomTo(was, to, { x: area!.width / 2, y: area!.height / 2 }),
    );

  const onWheel = useEffectEvent((event: WheelEvent) => {
    if (!view) return;
    event.preventDefault();
    // Firefox tells lines, 16 px high, for a wheel with steps.
    const unit = event.deltaMode === 0 ? 1 : 16;
    const [dx, dy] = [event.deltaX * unit, event.deltaY * unit];
    if (event.ctrlKey || event.metaKey) {
      const factor = Math.exp(
        (-Math.sign(dy) * Math.min(25, Math.abs(dy))) / 100,
      );
      const at = place(event);
      lookAt((was) => zoomTo(was, was.scale * factor, at));
    } else if (event.shiftKey && dx === 0) lookAt((was) => panBy(was, -dy, 0));
    else lookAt((was) => panBy(was, -dx, -dy));
  });
  useEffect(() => {
    // React's own listener is passive and could not keep the page still.
    const wheel = (event: WheelEvent) => onWheel(event);
    host?.addEventListener("wheel", wheel, { passive: false });
    return () => host?.removeEventListener("wheel", wheel);
  }, [host]);

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (!view || event.defaultPrevented) return;
    if (typingIn(event.target) || modalOpen()) return;
    const mod = event.ctrlKey || event.metaKey;
    if (mod || event.altKey) {
      if (
        !mod ||
        event.altKey ||
        event.shiftKey ||
        event.key.toLowerCase() !== "z" ||
        readOnly
      )
        return;
      event.preventDefault();
      if (canUndo) board.undo();
      return;
    }
    if (event.key === " ") {
      if ((event.target as Element).closest?.("button, a, summary")) return;
      event.preventDefault();
      setSpaceHeld(true);
      return;
    }
    const next = toolFor(event.key);
    if (event.key === "+") zoomAround(scaleStep(view.scale, 1));
    else if (event.key === "-") zoomAround(scaleStep(view.scale, -1));
    else if (next && !readOnly) setPicked(next);
    else return;
    event.preventDefault();
  });
  useEffect(() => {
    const down = (event: KeyboardEvent) => onKey(event);
    const up = (event: KeyboardEvent) => {
      if (event.key === " ") setSpaceHeld(false);
    };
    const away = () => setSpaceHeld(false);
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", away);
    };
  }, []);

  const showNote = (note: Note) => {
    const box = skin!.layout.boxOf(note);
    lookAt((was) => reveal(was, box, free()));
  };
  const onNoteKey = (id: string, event: ReactKeyboardEvent) => {
    const index = notes.findIndex((note) => note.id === id);
    const note = notes[index];
    if (!note || event.ctrlKey || event.metaKey || event.altKey) return;
    const way = NUDGES[event.key];
    if (way) {
      const far = event.shiftKey ? NUDGE_FAR : NUDGE;
      const was = shift?.id === id ? shift : { x: 0, y: 0 };
      const by = { x: was.x + way.x * far, y: was.y + way.y * far };
      setShift({ id, ...by });
      showNote(moved(note.shape, by));
    } else if (event.key === "Enter") writeNote(note);
    // A Mac's "delete" is Backspace.
    else if (event.key === "Delete" || event.key === "Backspace") {
      const gone = board.erase(id);
      if (gone) board.erased([gone]);
      const beside = notes[index + 1] ?? notes[index - 1];
      focusNext.current = beside ? noteStopId(beside.id) : toolButtonId("note");
    } else return;
    event.preventDefault();
  };
  // One identity for all renders, so that a note is drawn again only when it
  // changed.
  const handlers = useRef({ onNoteKey, endShift, showNote, notes });
  useLayoutEffect(() => {
    handlers.current = { onNoteKey, endShift, showNote, notes };
  });
  const noteKey = useCallback(
    (id: string, event: ReactKeyboardEvent<HTMLElement>) =>
      handlers.current.onNoteKey(id, event),
    [],
  );
  const noteDone = useCallback(() => handlers.current.endShift(), []);
  const noteFocus = useCallback((id: string) => {
    const note = handlers.current.notes.find((each) => each.id === id);
    if (note) handlers.current.showNote(note.shape);
  }, []);

  return (
    <div className="whiteboard" onPointerDownCapture={() => setFollows(false)}>
      <div
        ref={setHost}
        className="whiteboard-surface"
        data-tool={spaceHeld ? "move" : tool}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={(event) => {
          fingers.current.delete(event.pointerId);
          dropGesture();
        }}
        // The middle button would start the browser's own scrolling.
        onMouseDown={(event) => {
          if (event.button === 1) event.preventDefault();
        }}
      >
        <canvas
          ref={main}
          role="img"
          aria-label={t("whiteboard.elements", { count: elements.length })}
          width={area ? Math.round(area.width * area.density) : 0}
          height={area ? Math.round(area.height * area.density) : 0}
        />
        <canvas
          ref={draft}
          aria-hidden="true"
          width={area ? Math.round(area.width * area.density) : 0}
          height={area ? Math.round(area.height * area.density) : 0}
        />
        {view && skin ? (
          <>
            <div
              className="whiteboard-notes"
              style={{
                transform: `scale(${view.scale}) translate(${-view.x}px, ${-view.y}px)`,
              }}
            >
              {notes.map((note) => {
                const { x, y } =
                  note.id === shift?.id
                    ? moved(note.shape, shift).data
                    : note.shape.data;
                return note.id === writing?.id ? null : (
                  <NoteStop
                    key={note.id}
                    id={note.id}
                    label={labelOf(note)}
                    x={x}
                    y={y}
                    height={skin.layout.boxOf(note.shape).h}
                    own={mayChange(note)}
                    onFocus={noteFocus}
                    onKeyDown={noteKey}
                    onDone={noteDone}
                  />
                );
              })}
              {writing ? (
                <NoteField
                  key={writing.id ?? "new"}
                  draft={writing}
                  onEnd={endWriting}
                />
              ) : null}
            </div>
            <Cursors board={board} view={view} nameOf={nameOf} />
          </>
        ) : null}
      </div>
      <div role="status">
        {partial ? (
          <span className="whiteboard-more">
            <span className="lr-message-spinner" aria-hidden="true" />
            <span className="sr-only">{t("whiteboard.more")}</span>
          </span>
        ) : null}
      </div>
      <div ref={setBars} className="whiteboard-bars">
        <div className="whiteboard-bars__middle">
          {full && !partial && !readOnly ? (
            <p role="status" className="whiteboard-notice">
              {t("whiteboard.full")}
            </p>
          ) : null}
          <ToolBar
            tool={tool}
            onTool={(next, keyboard) => {
              setPicked(next);
              if (next === "note" && keyboard) newNoteInMiddle();
            }}
            color={color}
            onColor={setColor}
            size={size}
            onSize={setSize}
            full={full}
            canUndo={canUndo}
            onUndo={() => board.undo()}
            readOnly={readOnly}
          />
        </div>
        <ZoomBar
          scale={scale}
          onStep={(way) => zoomAround(scaleStep(scale, way))}
          onReset={() => zoomAround(1)}
          onShowAll={() => {
            setFollows(true);
            setFitted(null);
          }}
        />
      </div>
    </div>
  );
}
