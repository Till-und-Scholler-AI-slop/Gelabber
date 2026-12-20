// The wheel, mouse, fingers and keys that zoom a watched Live and move the
// visible part (GEL-218); zoom.ts has the math. Wheel and touch listeners
// are this hook's own, as React's are passive and could not keep the page
// from zooming or scrolling along.

import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type Dispatch,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  type SetStateAction,
} from "react";

import {
  coverOf,
  isZoomed,
  keyZoom,
  wheelScale,
  zoomTo,
  zoomTransform,
  type Cover,
  type Point,
  type Zoom,
} from "./zoom.ts";

/** A press that moved less than this is not a drag. */
const DRAG_START_PX = 4;
/** On a tile narrower than this the label goes under the buttons. */
const NARROW_PX = 480;

type Finger = { x: number; y: number; at: Point };

export function useLiveZoom({
  on,
  oneFinger,
  zoom,
  setZoom,
  figureRef,
  videoRef,
}: {
  /** This tile's picture can be zoomed: someone else's Live, in front. */
  on: boolean;
  /** One finger moves the zoomed picture, as no page scrolls here. */
  oneFinger: boolean;
  zoom: Zoom;
  setZoom: Dispatch<SetStateAction<Zoom>>;
  figureRef: RefObject<HTMLElement | null>;
  videoRef: RefObject<HTMLVideoElement | null>;
}) {
  const [box, setBox] = useState<{ cover: Cover; narrow: boolean } | null>(
    null,
  );
  const cover = on ? (box?.cover ?? null) : null;
  useEffect(() => {
    const figure = figureRef.current;
    const video = videoRef.current;
    if (!on || !figure || !video) return;
    const measure = () => {
      const tile = { width: figure.offsetWidth, height: figure.offsetHeight };
      const picture = { width: video.videoWidth, height: video.videoHeight };
      // Between two streams the last size holds.
      if (!tile.width || !tile.height || !picture.width) return;
      const next = {
        cover: coverOf(tile, picture),
        narrow: tile.width < NARROW_PX,
      };
      setBox((was) =>
        was?.cover.x === next.cover.x &&
        was.cover.y === next.cover.y &&
        was.narrow === next.narrow
          ? was
          : next,
      );
    };
    const observer = new ResizeObserver(measure);
    observer.observe(figure);
    video.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      video.removeEventListener("resize", measure);
    };
  }, [on, figureRef, videoRef]);

  /** Where on the tile something is, from 0 to 1. */
  const place = (event: { clientX: number; clientY: number }): Point => {
    const rect = figureRef.current!.getBoundingClientRect();
    return {
      x: (event.clientX - rect.left) / rect.width,
      y: (event.clientY - rect.top) / rect.height,
    };
  };

  const onWheel = useEffectEvent((event: WheelEvent) => {
    if (!cover || !(event.ctrlKey || event.metaKey)) return;
    event.preventDefault();
    const at = place(event);
    setZoom((was) => zoomTo(was, wheelScale(was.scale, event), at, at, cover));
  });

  const fingers = useRef<Finger[] | null>(null);
  const onTouch = useEffectEvent((event: TouchEvent) => {
    const touches = [...event.touches].filter((touch) =>
      figureRef.current?.contains(touch.target as Node),
    );
    const before = fingers.current;
    fingers.current = null;
    // An event that cannot be cancelled: the browser scrolls already.
    if (!cover || (event.type === "touchmove" && !event.cancelable)) return;
    const two = touches.length === 2;
    const one =
      touches.length === 1 &&
      oneFinger &&
      isZoomed(zoom) &&
      touches[0]!.target === videoRef.current;
    if (!two && !one) return;
    const now = touches.map((touch) => ({
      x: touch.clientX,
      y: touch.clientY,
      at: place(touch),
    }));
    fingers.current = now;
    // A single finger's tap stays one.
    if (event.cancelable && (two || event.type === "touchmove"))
      event.preventDefault();
    if (event.type !== "touchmove" || before?.length !== now.length) return;
    const from = middle(before);
    const to = middle(now);
    const spread = (two && distance(now) / distance(before)) || 1;
    setZoom((was) => zoomTo(was, was.scale * spread, from, to, cover));
  });

  useEffect(() => {
    const figure = figureRef.current;
    if (!on || !figure) return;
    const wheel = (event: WheelEvent) => onWheel(event);
    const touch = (event: TouchEvent) => onTouch(event);
    const touches = [
      "touchstart",
      "touchmove",
      "touchend",
      "touchcancel",
    ] as const;
    figure.addEventListener("wheel", wheel, { passive: false });
    for (const type of touches)
      figure.addEventListener(type, touch, { passive: false });
    return () => {
      figure.removeEventListener("wheel", wheel);
      for (const type of touches) figure.removeEventListener(type, touch);
    };
  }, [on, figureRef]);

  const drag = useRef<{
    pointer: number;
    x: number;
    y: number;
    at: Point;
  } | null>(null);
  /** The last press moved the picture: its click is none. */
  const moved = useRef(false);

  return {
    zoomed: cover !== null && isZoomed(zoom),
    narrow: box?.narrow ?? false,
    transform: cover ? zoomTransform(zoom, cover) : undefined,
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      moved.current = false;
      const video = videoRef.current;
      if (
        !cover ||
        !isZoomed(zoom) ||
        event.button !== 0 ||
        event.pointerType === "touch" ||
        event.target !== video
      )
        return;
      drag.current = {
        pointer: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        at: place(event),
      };
      video.setPointerCapture(event.pointerId);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const dragged = drag.current;
      if (!cover || dragged?.pointer !== event.pointerId) return;
      if (
        !moved.current &&
        Math.hypot(event.clientX - dragged.x, event.clientY - dragged.y) <
          DRAG_START_PX
      )
        return;
      moved.current = true;
      const from = dragged.at;
      const to = place(event);
      dragged.at = to;
      setZoom((was) => zoomTo(was, was.scale, from, to, cover));
    },
    onPointerEnd: () => {
      drag.current = null;
    },
    /** Whether a click, or a double click, only ends a drag. A key's click
     * on a button has no presses (`detail` 0) and always counts. */
    endsDrag: (event: MouseEvent<HTMLElement>) =>
      moved.current && event.detail > 0,
    /** Returns whether the key was the zoom's. */
    onKeyDown: (event: KeyboardEvent<HTMLElement>): boolean => {
      if (
        !cover ||
        event.target !== event.currentTarget ||
        event.defaultPrevented
      )
        return false;
      const next = keyZoom(zoom, event, cover);
      if (!next) return false;
      event.preventDefault();
      setZoom(next);
      return true;
    },
  };
}

const distance = ([a, b]: Finger[]): number =>
  Math.hypot(a!.x - b!.x, a!.y - b!.y);

const middle = (fingers: Finger[]): Point => ({
  x: fingers.reduce((sum, finger) => sum + finger.at.x, 0) / fingers.length,
  y: fingers.reduce((sum, finger) => sum + finger.at.y, 0) / fingers.length,
});
