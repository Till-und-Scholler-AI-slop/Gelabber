// How far a watched Live is zoomed in and which part of it shows (GEL-218).
// Everything is in fractions, of the tile or of the picture, so a zoom stays
// right when the tile, the window or the Live's size changes.

export const ZOOM_MIN = 1;
export const ZOOM_MAX = 4;
/** One wheel step or key press: 25 %. */
export const ZOOM_STEP = 0.25;
/** An arrow key moves the visible part by this much of the tile. */
export const PAN_STEP = 0.1;

export type Point = { x: number; y: number };

/** `center`: the point of the picture in the middle of the tile. */
export type Zoom = { scale: number; center: Point };

/** The whole picture. */
export const WHOLE: Zoom = { scale: ZOOM_MIN, center: { x: 0.5, y: 0.5 } };

/** How much of the tile the unzoomed picture covers: 1 on one axis, less on
 * the other where it is letterboxed. */
export type Cover = Point;

/** `object-fit: contain` of a picture in a tile, each given as its size. */
export function coverOf(
  tile: { width: number; height: number },
  picture: { width: number; height: number },
): Cover {
  const ratio =
    (picture.width * tile.height) / (picture.height * tile.width) || 1;
  return Number.isFinite(ratio)
    ? { x: Math.min(1, ratio), y: Math.min(1, 1 / ratio) }
    : { x: 1, y: 1 };
}

/** In whole percent, as the label shows it. */
export const zoomPercent = (zoom: Zoom): number => Math.round(zoom.scale * 100);

/** A pinch can end a hair above 100 %: that is the whole picture. */
export const isZoomed = (zoom: Zoom): boolean => zoomPercent(zoom) > 100;

const clamp = (value: number, min: number, max: number) =>
  Math.min(max, Math.max(min, value));

/** The middle of the visible part on one axis, kept so far inside that no
 * edge of the picture comes into the tile; centred where all of it shows. */
function inside(center: number, scale: number, cover: number): number {
  const half = Math.min(1, 1 / (scale * cover)) / 2;
  return clamp(center, half, 1 - half);
}

/** `zoom` pulled back inside the limits and the picture's edges. */
export function within(zoom: Zoom, cover: Cover): Zoom {
  const scale = clamp(zoom.scale, ZOOM_MIN, ZOOM_MAX);
  return {
    scale,
    center: {
      x: inside(zoom.center.x, scale, cover.x),
      y: inside(zoom.center.y, scale, cover.y),
    },
  };
}

/** Zooms to `scale` and brings the point of the picture at `from` to `to`,
 * both places in the tile from 0 to 1: the wheel keeps the point under the
 * pointer, a drag keeps the scale, a pinch does both. */
export function zoomTo(
  zoom: Zoom,
  scale: number,
  from: Point,
  to: Point,
  cover: Cover,
): Zoom {
  const was = within(zoom, cover);
  const next = clamp(scale, ZOOM_MIN, ZOOM_MAX);
  const axis = (key: "x" | "y") =>
    was.center[key] +
    (from[key] - 0.5) / (was.scale * cover[key]) -
    (to[key] - 0.5) / (next * cover[key]);
  return within({ scale: next, center: { x: axis("x"), y: axis("y") } }, cover);
}

const MIDDLE: Point = { x: 0.5, y: 0.5 };

/** Moves the visible part by a share of the tile. */
export const panBy = (zoom: Zoom, by: Point, cover: Cover): Zoom =>
  zoomTo(zoom, zoom.scale, { x: 0.5 + by.x, y: 0.5 + by.y }, MIDDLE, cover);

/** A wheel turn this far, in pixels, is a step of a mouse wheel. Less is a
 * trackpad, or its pinch: a run of small moves that zoom as far as the
 * fingers do. */
const WHEEL_STEP_PX = 40;

/** The scale after a wheel event with Ctrl or ⌘. */
export function wheelScale(
  scale: number,
  event: Pick<WheelEvent, "deltaY" | "deltaMode">,
): number {
  // Read first: Firefox gives lines only to a page that asks for the mode.
  const pixels = event.deltaMode === 0;
  const delta = event.deltaY;
  if (pixels && Math.abs(delta) < WHEEL_STEP_PX)
    return scale * Math.exp(-delta / 100);
  return scale - Math.sign(delta) * ZOOM_STEP;
}

/** The zoom after a key on the focused picture; null for a key that is not
 * the zoom's, as the arrows while the whole picture shows. */
export function keyZoom(
  zoom: Zoom,
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">,
  cover: Cover,
): Zoom | null {
  if (event.ctrlKey || event.metaKey || event.altKey) return null;
  const scaled = (by: number) =>
    zoomTo(zoom, zoom.scale + by, MIDDLE, MIDDLE, cover);
  const moved = (x: number, y: number) =>
    isZoomed(zoom) ? panBy(zoom, { x, y }, cover) : null;
  switch (event.key) {
    case "+":
      return scaled(ZOOM_STEP);
    case "-":
    case "−":
      return scaled(-ZOOM_STEP);
    case "0":
      return WHOLE;
    case "ArrowLeft":
      return moved(-PAN_STEP, 0);
    case "ArrowRight":
      return moved(PAN_STEP, 0);
    case "ArrowUp":
      return moved(0, -PAN_STEP);
    case "ArrowDown":
      return moved(0, PAN_STEP);
    default:
      return null;
  }
}

/** The picture's `transform`, on an element as large as the tile; none at
 * 100 %. */
export function zoomTransform(zoom: Zoom, cover: Cover): string | undefined {
  if (!isZoomed(zoom)) return undefined;
  const { scale, center } = within(zoom, cover);
  const shift = (key: "x" | "y") =>
    `${(0.5 - center[key]) * scale * cover[key] * 100}%`;
  return `translate(${shift("x")}, ${shift("y")}) scale(${scale})`;
}
