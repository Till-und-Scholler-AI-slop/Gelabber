// The floating view's picture and its bar (GEL-147): "Zurück zum Anruf",
// with several Lives the step between them, the place and size, and
// "Ausblenden" over the same tile the stage shows. The tile plays the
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
  CheckIcon,
  ChevronIcon,
  MinimizeIcon,
  MoveIcon,
  SpeakerIcon,
} from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { pageZoom } from "../interface/zoom.ts";
import {
  FLOAT_CORNERS,
  hideFloatingLive,
  moveFloatingLive,
  nearestCorner,
  resizeFloatingLive,
  useFloatingLive,
  type FloatingLive as Live,
  type FloatSize,
} from "./floatingLive.ts";
import { toggleSourceWatch } from "./session.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import "./floating.css";

/** A press that moved less than this is not a drag. */
const DRAG_START_PX = 4;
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
  /** Which of the watched Lives this is, from 1. */
  position: { index: number; total: number };
  /** The narrow layout: a strip under the header. */
  docked: boolean;
  onStep: (by: 1 | -1) => void;
  /** "Zurück zum Anruf", and a press on the picture. */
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
 * The view's buttons go with it ("Ausblenden", "Zurück zum Anruf", the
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
  position,
  onStep,
  onBack,
  view,
}: Props & { view: { current: HTMLElement | null } }) {
  const t = useT(texts);
  const corner = useFloatingLive((state) => state.corner);
  const size = useFloatingLive((state) => state.size);
  const area = useRef<HTMLDivElement>(null);
  /** A drag just ended: the click that follows it is no press. */
  const dropped = useRef(false);
  const [dragging, setDragging] = useState(false);
  useJumpShift(view, corner);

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
        moveFloatingLive(
          nearestCorner(
            box.left + box.width / 2,
            box.top + box.height / 2,
            area.current.getBoundingClientRect(),
          ),
        );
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
        aria-label={t("float.label")}
        data-dragging={dragging || undefined}
        onPointerDown={onPointerDown}
        onClickCapture={swallowDropClick}
      >
        <div className="live-float-bar">
          <Button
            size="sm"
            variant="ghost"
            icon={<SpeakerIcon size={15} />}
            onClick={onBack}
            aria-label={t("float.back")}
            title={t("float.back")}
            className="live-float-back"
          >
            <span className="live-float-back-label">{t("float.back")}</span>
          </Button>
          <Stepper position={position} onStep={onStep} />
          <span className="live-float-grip" aria-hidden="true" />
          <PlaceMenu />
          <IconButton
            size="xs"
            label={t("float.hide")}
            title={t("float.hideTitle")}
            icon={<MinimizeIcon size={15} />}
            onClick={() => hideFloatingLive(live.owner)}
          />
        </div>
        <VoiceTile
          key={live.owner}
          stream={live.stream}
          label={t("room.liveTile", { name })}
          screen
          liveCaption={{ name, watchers: null }}
          onSelect={onBack}
          fullscreenOnDoubleClick={false}
          sourceWatch={{
            watching: true,
            toggle: () => toggleSourceWatch(live.owner, "s"),
            owner: live.owner,
          }}
        />
      </section>
    </div>
  );
}

/**
 * In a bottom corner the view takes the end of the page's width: "Zu den
 * neuesten Nachrichten" centres in what is left beside it (chat.css
 * `.lr-jump-latest`, `--lr-live-float-shift`).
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
  position,
  onStep,
  onBack,
  view,
}: Props & { view: { current: HTMLElement | null } }) {
  const t = useT(texts);
  useDockSpace(view);
  return (
    <section
      ref={view}
      className="live-float live-float-docked"
      aria-label={t("float.label")}
    >
      <div className="live-float-dock-picture">
        <VoiceTile
          key={live.owner}
          stream={live.stream}
          label={t("room.liveTile", { name })}
          screen
          caption={false}
          onSelect={onBack}
          fullscreenOnDoubleClick={false}
        />
      </div>
      <p className="live-float-dock-name">
        <span className="lr-live-badge">{t("live.badge")}</span>
        <span>{name}</span>
      </p>
      <Stepper position={position} onStep={onStep} />
      <IconButton
        size="sm"
        label={t("float.back")}
        icon={<SpeakerIcon size={17} />}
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
function PlaceMenu() {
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
