// The floating view's picture and its bar (GEL-147): "Zurück zu Sofa", whose
// Live it is, with several Lives the step between them, the place and size,
// and "Ausblenden" over the same tile the stage shows. The tile plays the
// call's `MediaStream` as the stage does, so the picture is decoded once
// however many places show it, and this view exists only while the stage
// does not (FloatingLiveHost.tsx). In the narrow layout the view docks
// under the header as a strip instead, in the Live banner's place.

import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
} from "react";

import {
  ArrowRightIcon,
  CheckIcon,
  ChevronIcon,
  MinimizeIcon,
  MoveIcon,
} from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { pageZoom } from "../interface/zoom.ts";
import {
  FLOAT_CORNERS,
  hideFloatingLive,
  moveFloatingLive,
  nearestCorner,
  resizeFloatingLive,
  useFloatingLive,
  type FloatCorner,
  type FloatingLive as Live,
  type FloatSize,
} from "./floatingLive.ts";
import { toggleSourceWatch } from "./session.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import "./floating.css";

/** A press that moved less than this is not a drag. */
const DRAG_START_PX = 4;
/** index.css `--lr-dur` and `--lr-ease-standard`: a move to another corner
 * or size; `--lr-dur-exit` and `--lr-ease-exit`: "Ausblenden". */
const GLIDE = { duration: 180, easing: "cubic-bezier(0.2, 0, 0, 1)" };
const LEAVE = { duration: 130, easing: "cubic-bezier(0.4, 0, 1, 1)" };
const SIZES: readonly FloatSize[] = ["small", "large"];
const CORNER_NAMES = {
  "top-left": "float.corner.topLeft",
  "top-right": "float.corner.topRight",
  "bottom-left": "float.corner.bottomLeft",
  "bottom-right": "float.corner.bottomRight",
} as const;

type Props = {
  live: Live;
  /** The owner's name. */
  name: string;
  /** The call's channel, for "Zurück zu Sofa"; null while unknown. */
  channel: string | null;
  /** Which of the watched Lives this is, from 1. */
  position: { index: number; total: number };
  /** The narrow layout: a strip under the header. */
  docked: boolean;
  onStep: (by: 1 | -1) => void;
  /** "Zurück zu Sofa", and a press on the picture. */
  onBack: () => void;
};

export function FloatingLive(props: Props) {
  const view = useRef<HTMLElement>(null);
  useFocusHandOff(view);
  return props.docked ? (
    <DockedLive {...props} view={view} />
  ) : (
    <FloatingBox {...props} view={view} />
  );
}

/**
 * The view's buttons go with it ("Ausblenden", "Zurück zu Sofa", the
 * Live ending): focus that was in it goes to the page instead of nowhere,
 * as when a Live's watcher list goes.
 */
function useFocusHandOff(view: { current: HTMLElement | null }) {
  useLayoutEffect(() => {
    const element = view.current;
    return () => {
      if (!element?.contains(document.activeElement)) return;
      requestAnimationFrame(() => {
        if (document.activeElement !== document.body) return;
        (
          document.getElementById("workspace-content") ??
          document.getElementById("app-content")
        )?.focus({ preventScroll: true });
      });
    };
  }, [view]);
}

function FloatingBox({
  live,
  name,
  channel,
  position,
  onStep,
  onBack,
  view,
}: Props & { view: { current: HTMLElement | null } }) {
  const t = useT(texts);
  const reduced = useReducedMotion();
  const corner = useFloatingLive((state) => state.corner);
  const size = useFloatingLive((state) => state.size);
  const area = useRef<HTMLDivElement>(null);
  /** A drag just ended: the click that follows it is no press. */
  const dropped = useRef(false);
  const [dragging, setDragging] = useState(false);
  useJumpShift(view, corner);
  useSaveBarRoom(area);
  const glideFrom = useGlide(view, corner, size, reduced);
  const said = useMoveReport(corner, size);
  const back = channel ? t("float.back", { channel }) : t("float.backCall");
  /** "Ausblenden": the view leaves the way it came, then goes. */
  const leaving = useRef(false);
  const hide = () => {
    const element = view.current;
    if (reduced || !element) {
      hideFloatingLive(live.owner);
      return;
    }
    if (leaving.current) return;
    leaving.current = true;
    const animation = element.animate(
      [
        { opacity: 1 },
        { opacity: 0, transform: "translateY(8px) scale(0.98)" },
      ],
      { ...LEAVE, fill: "forwards" },
    );
    const done = () => hideFloatingLive(live.owner);
    animation.finished.then(done, done);
  };

  // Ends a drag that is under way when the view goes.
  const stopDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => stopDrag.current?.(), []);

  // The label, the picture and the bar between its buttons are the
  // handle; the icon buttons and the picture's own actions are not. The
  // moves are followed on the window, as a quick one leaves the view
  // before it has moved.
  const onPointerDown = (event: PointerEvent<HTMLElement>) => {
    if (
      event.button !== 0 ||
      stopDrag.current ||
      (event.target as Element).closest(
        ".ui-icon-button, .voice-video-actions, .ui-popover",
      )
    )
      return;
    dropped.current = false;
    const pointer = event.pointerId;
    const start = { x: event.clientX, y: event.clientY };
    let moving = false;
    const move = (event: globalThis.PointerEvent) => {
      const element = view.current;
      if (event.pointerId !== pointer || !element) return;
      const x = event.clientX - start.x;
      const y = event.clientY - start.y;
      if (!moving) {
        // A press that does not move stays a press of what it pressed.
        if (Math.hypot(x, y) < DRAG_START_PX) return;
        moving = true;
        setDragging(true);
      }
      // The pointer moves in screen pixels, the style in the page's own.
      const zoom = pageZoom(element);
      element.style.translate = `${x / zoom}px ${y / zoom}px`;
    };
    const end = (event: globalThis.PointerEvent) => {
      if (event.pointerId !== pointer) return;
      stop();
      const element = view.current;
      if (!moving || !element) return;
      dropped.current = true;
      if (event.type === "pointerup" && area.current) {
        move(event);
        const box = element.getBoundingClientRect();
        const next = nearestCorner(
          box.left + box.width / 2,
          box.top + box.height / 2,
          area.current.getBoundingClientRect(),
        );
        // A drop into another corner glides there from where it was let
        // go; one back into its own corner keeps no origin for later.
        if (next !== useFloatingLive.getState().corner) glideFrom(box);
        moveFloatingLive(next);
      }
      element.style.translate = "";
      setDragging(false);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      stopDrag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    stopDrag.current = stop;
  };
  const swallowDropClick = (event: MouseEvent<HTMLElement>) => {
    if (!dropped.current) return;
    dropped.current = false;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div
      ref={area}
      className="live-float-area"
      data-corner={corner}
      data-size={size}
    >
      <section
        ref={view}
        className="live-float"
        aria-label={t("float.label", { name })}
        data-dragging={dragging || undefined}
        onPointerDown={onPointerDown}
        onClickCapture={swallowDropClick}
      >
        <div className="live-float-bar">
          <IconButton
            size="xs"
            label={back}
            title={back}
            icon={<ArrowRightIcon size={15} className="rotate-180" />}
            onClick={onBack}
          />
          <p className="live-float-who">
            <span className="lr-live-badge">{t("live.badge")}</span>
            <span className="live-float-name">{name}</span>
          </p>
          <Stepper position={position} onStep={onStep} />
          <span className="live-float-grip" aria-hidden="true" />
          <PlaceMenu onBeforeChange={() => glideFrom()} />
          <IconButton
            size="xs"
            label={t("float.hide")}
            title={t("float.hideTitle")}
            icon={<MinimizeIcon size={15} />}
            onClick={hide}
          />
        </div>
        <VoiceTile
          key={live.owner}
          stream={live.stream}
          label={t("room.liveTile", { name })}
          picture={{ userId: live.owner, kind: "s" }}
          screen
          // The bar says whose Live it is.
          caption={false}
          onSelect={onBack}
          fullscreen={false}
          sourceWatch={{
            watching: true,
            toggle: () => toggleSourceWatch(live.owner, "s"),
            owner: live.owner,
            ownerName: name,
          }}
        />
        <span role="status" className="sr-only">
          {said}
        </span>
      </section>
    </div>
  );
}

/**
 * A new corner or size glides there from where the view was, keeping the
 * corner it is fixed to; with less motion it is there at once. Returns the
 * way to say where it was: its place before the menu's choice, or where a
 * drag let go.
 */
/**
 * A settings page's "unsaved changes" bar (`.settings-save-bar.is-dirty`):
 * a view in a bottom corner ends above it wherever it stands, stuck to the
 * bottom of a long form or higher up under a short one. Its top, measured
 * from the window's bottom, goes to `--live-float-save-bar`
 * (floating.css). An anchor cannot reach it in the page's scroll
 * container. Measured again when something scrolls, the window changes, or
 * the form is typed in or pressed (the bar comes and goes with them).
 */
function useSaveBarRoom(area: { current: HTMLElement | null }): void {
  useLayoutEffect(() => {
    let frame = 0;
    const measure = () => {
      frame = 0;
      const element = area.current;
      if (!element) return;
      const bar = document.querySelector(".settings-save-bar.is-dirty");
      if (!bar) {
        element.style.removeProperty("--live-float-save-bar");
        return;
      }
      const above = window.innerHeight - bar.getBoundingClientRect().top;
      element.style.setProperty(
        "--live-float-save-bar",
        `${Math.max(0, above) / pageZoom(element)}px`,
      );
    };
    const queue = () => {
      if (!frame) frame = requestAnimationFrame(measure);
    };
    measure();
    const events = ["scroll", "resize", "input", "click"] as const;
    for (const event of events)
      window.addEventListener(event, queue, { capture: true, passive: true });
    return () => {
      cancelAnimationFrame(frame);
      for (const event of events)
        window.removeEventListener(event, queue, { capture: true });
    };
  });
}

function useGlide(
  view: { current: HTMLElement | null },
  corner: FloatCorner,
  size: FloatSize,
  reduced: boolean,
): (at?: DOMRect) => void {
  const from = useRef<DOMRect | null>(null);
  useLayoutEffect(() => {
    const element = view.current;
    const before = from.current;
    from.current = null;
    if (!element || !before || reduced) return;
    const after = element.getBoundingClientRect();
    const zoom = pageZoom(element);
    const left = corner.endsWith("left");
    const top = corner.startsWith("top");
    const dx =
      (left ? before.left - after.left : before.right - after.right) / zoom;
    const dy =
      (top ? before.top - after.top : before.bottom - after.bottom) / zoom;
    if (Math.abs(dx) < 1 && Math.abs(dy) < 1 && before.width === after.width)
      return;
    element.animate(
      [
        { translate: `${dx}px ${dy}px`, width: `${before.width / zoom}px` },
        { translate: "0px 0px", width: `${after.width / zoom}px` },
      ],
      GLIDE,
    );
  }, [view, corner, size, reduced]);
  return (at?: DOMRect) => {
    from.current = at ?? view.current?.getBoundingClientRect() ?? null;
  };
}

/** Where the view went, for a screen reader: said once it moved or took
 * another size, not when it comes. */
function useMoveReport(corner: FloatCorner, size: FloatSize): string {
  const t = useT(texts);
  const [said, setSaid] = useState("");
  const [was, setWas] = useState({ corner, size });
  if (was.corner !== corner || was.size !== size) {
    setWas({ corner, size });
    setSaid(
      was.corner !== corner
        ? t("float.moved", { corner: t(CORNER_NAMES[corner]) })
        : t("float.resized", { size: t(`float.size.${size}`) }),
    );
  }
  return said;
}

/**
 * In a bottom corner the view takes the end of the page's width: "Zu den
 * neuesten Nachrichten" and "Zurück zur vorherigen Stelle" centre in what
 * is left beside it (chat.css
 * `.lr-jump-pills`, `--lr-live-float-shift`).
 */
function useJumpShift(view: { current: HTMLElement | null }, corner: string) {
  useLayoutEffect(() => {
    const element = view.current;
    const root = document.documentElement;
    if (!element || !corner.startsWith("bottom")) return;
    const side = corner.endsWith("left") ? 1 : -1;
    const set = () =>
      root.style.setProperty(
        "--lr-live-float-shift",
        // The view and the 16px it keeps from the page's edge, halved:
        // the middle of the rest.
        `${(side * (element.getBoundingClientRect().width / pageZoom(element) + 16)) / 2}px`,
      );
    set();
    const observer = new ResizeObserver(set);
    observer.observe(element);
    return () => {
      observer.disconnect();
      root.style.removeProperty("--lr-live-float-shift");
    };
  }, [view, corner]);
}

/** The narrow layout: picture, whose Live, the step, back and hide in one
 * row under the header (the Live banner's place). */
function DockedLive({
  live,
  name,
  channel,
  position,
  onStep,
  onBack,
  view,
}: Props & { view: { current: HTMLElement | null } }) {
  const t = useT(texts);
  useDockSpace(view);
  const back = channel ? t("float.back", { channel }) : t("float.backCall");
  return (
    <section
      ref={view}
      className="live-float live-float-docked"
      aria-label={t("float.label", { name })}
    >
      <div className="live-float-dock-picture">
        <VoiceTile
          key={live.owner}
          stream={live.stream}
          label={t("room.liveTile", { name })}
          screen
          caption={false}
          onSelect={onBack}
          fullscreen={false}
        />
      </div>
      <p className="live-float-dock-name">
        <span className="lr-live-badge">{t("live.badge")}</span>
        <span>{name}</span>
      </p>
      <Stepper position={position} onStep={onStep} />
      <IconButton
        size="sm"
        label={back}
        title={back}
        icon={<ArrowRightIcon size={17} className="rotate-180" />}
        onClick={onBack}
      />
      <IconButton
        size="sm"
        label={t("float.hide")}
        title={t("float.hideTitle")}
        icon={<MinimizeIcon size={17} />}
        onClick={() => hideFloatingLive(live.owner)}
      />
    </section>
  );
}

/** The docked strip's height, as room the message pane keeps under its
 * header (chat.css `.lr-live-dock-slot`). */
function useDockSpace(view: { current: HTMLElement | null }) {
  useLayoutEffect(() => {
    const element = view.current;
    if (!element) return;
    const root = document.documentElement;
    const set = () =>
      root.style.setProperty(
        "--lr-live-dock-space",
        `${element.getBoundingClientRect().height / pageZoom(element)}px`,
      );
    set();
    root.dataset.liveDock = "";
    const observer = new ResizeObserver(set);
    observer.observe(element);
    return () => {
      observer.disconnect();
      root.style.removeProperty("--lr-live-dock-space");
      delete root.dataset.liveDock;
    };
  }, [view]);
}

/** With several Lives watched: which one of how many, and the way to the
 * others. */
function Stepper({
  position,
  onStep,
}: {
  position: { index: number; total: number };
  onStep: (by: 1 | -1) => void;
}) {
  const t = useT(texts);
  if (position.total < 2) return null;
  return (
    <div
      className="live-float-stepper"
      role="group"
      aria-label={t("float.position", {
        n: String(position.index),
        total: String(position.total),
      })}
    >
      <IconButton
        size="xs"
        label={t("float.previous")}
        icon={<ChevronIcon size={15} className="rotate-90" />}
        onClick={() => onStep(-1)}
      />
      <span aria-hidden="true">
        {position.index}/{position.total}
      </span>
      <IconButton
        size="xs"
        label={t("float.next")}
        icon={<ChevronIcon size={15} className="-rotate-90" />}
        onClick={() => onStep(1)}
      />
    </div>
  );
}

/** The corner and the size, chosen from a menu: the button stays under the
 * pointer whatever is picked. */
function PlaceMenu({ onBeforeChange }: { onBeforeChange: () => void }) {
  const t = useT(texts);
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const corner = useFloatingLive((state) => state.corner);
  const size = useFloatingLive((state) => state.size);
  const item = (
    key: string,
    checked: boolean,
    label: string,
    pick: () => void,
  ) => (
    <button
      key={key}
      type="button"
      role="menuitemradio"
      aria-checked={checked}
      className="voice-menu-item"
      onClick={() => {
        setOpen(false);
        if (!checked) onBeforeChange();
        pick();
      }}
    >
      {checked ? (
        <CheckIcon size={17} />
      ) : (
        <span className="voice-menu-check" aria-hidden="true" />
      )}
      <span>
        <strong>{label}</strong>
      </span>
    </button>
  );
  return (
    <>
      <IconButton
        ref={anchor}
        size="xs"
        label={t("float.place")}
        aria-haspopup="menu"
        aria-expanded={open}
        icon={<MoveIcon size={15} />}
        onClick={() => setOpen((was) => !was)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("float.place")}
        role="menu"
        placement="bottom-end"
        className="live-float-menu"
      >
        <div role="none" className="voice-menu" onKeyDown={walkRadios}>
          {FLOAT_CORNERS.map((choice) =>
            item(choice, corner === choice, t(CORNER_NAMES[choice]), () =>
              moveFloatingLive(choice),
            ),
          )}
          <div className="voice-menu-separator" role="separator" />
          {SIZES.map((choice) =>
            item(choice, size === choice, t(`float.size.${choice}`), () =>
              resizeFloatingLive(choice),
            ),
          )}
        </div>
      </Popover>
    </>
  );
}

/** Up, down, Home and End walk the choices, as in any menu. */
function walkRadios(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitemradio"]',
    ),
  ];
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (at + (event.key === "ArrowDown" ? 1 : -1) + items.length) %
          items.length;
  items[next]?.focus();
}
