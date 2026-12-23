// Where a picture is cut and how it is turned before it is sent (GEL-345).
// All rectangles are in pixels of the picture as it stands after its turns.

import { clamp, type CropRect } from "../auth/avatarImage.ts";

type Size = { width: number; height: number };

/** Quarter turns clockwise. */
export type Turns = 0 | 1 | 2 | 3;

export type PictureEdit = {
  turns: Turns;
  crop: CropRect;
  /** The crop stays a square; otherwise each of its edges moves freely. */
  square: boolean;
};

/** The smallest crop is this share of the largest one. */
export const PICTURE_ZOOM_MAX = 10;

/** The edges a handle moves: -1 left or top, 1 right or bottom, 0 neither. */
export type Edges = { x: -1 | 0 | 1; y: -1 | 0 | 1 };

export function turnedSize({ width, height }: Size, turns: Turns): Size {
  return turns % 2 === 0 ? { width, height } : { width: height, height: width };
}

/** The whole picture, upright. */
export function untouched({ width, height }: Size): PictureEdit {
  return { turns: 0, crop: { x: 0, y: 0, width, height }, square: false };
}

/** Whether `edit` leaves `image` as it is, to the pixel. */
export function isUntouched(image: Size, { turns, crop }: PictureEdit) {
  const { width, height } = wholePixels(turnedSize(image, turns), crop);
  return turns === 0 && width === image.width && height === image.height;
}

/** A quarter turn clockwise; the crop keeps showing the same part. */
export function turnRight(image: Size, edit: PictureEdit): PictureEdit {
  const { x, y, width, height } = edit.crop;
  return {
    ...edit,
    turns: ((edit.turns + 1) % 4) as Turns,
    crop: {
      x: turnedSize(image, edit.turns).height - (y + height),
      y: x,
      width: height,
      height: width,
    },
  };
}

/** The largest square around the centre of `crop` that lies within it. */
export function squareIn({ x, y, width, height }: CropRect): CropRect {
  const side = Math.min(width, height);
  return {
    x: x + (width - side) / 2,
    y: y + (height - side) / 2,
    width: side,
    height: side,
  };
}

/** How far `crop` is zoomed into a picture of size `source`; 1 touches two
 *  opposite sides of it. */
export function zoomOf(source: Size, crop: CropRect): number {
  return Math.min(source.width / crop.width, source.height / crop.height);
}

/** `crop` after its `edges` moved by (dx, dy), inside `source`. */
export function moveEdges(
  source: Size,
  crop: CropRect,
  edges: Edges,
  dx: number,
  dy: number,
): CropRect {
  const [x, width] = moveEdge(crop.x, crop.width, edges.x, dx, source.width);
  const [y, height] = moveEdge(crop.y, crop.height, edges.y, dy, source.height);
  return { x, y, width, height };
}

function moveEdge(
  start: number,
  length: number,
  edge: -1 | 0 | 1,
  by: number,
  limit: number,
): [start: number, length: number] {
  // A square in a long picture can be smaller already.
  const least = Math.min(limit / PICTURE_ZOOM_MAX, length);
  const end = start + length;
  if (edge < 0) {
    const to = clamp(start + by, 0, end - least);
    return [to, end - to];
  }
  if (edge > 0) return [start, clamp(end + by, start + least, limit) - start];
  return [start, length];
}

/** `crop` on whole pixels: what is cut out is not blurred. */
export function wholePixels(source: Size, crop: CropRect): CropRect {
  const width = Math.max(1, Math.round(crop.width));
  const height = Math.max(1, Math.round(crop.height));
  return {
    x: Math.min(Math.round(crop.x), source.width - width),
    y: Math.min(Math.round(crop.y), source.height - height),
    width,
    height,
  };
}

/** The size with its longer side at most `side`. */
export function fitWithin({ width, height }: Size, side: number): Size {
  const scale = Math.min(1, side / Math.max(width, height));
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

/** Draws the whole turned picture, `scale` times its size, with its top left
 *  corner at (x, y). */
export function drawTurned(
  context: CanvasRenderingContext2D,
  image: ImageBitmap,
  turns: Turns,
  x: number,
  y: number,
  scale: number,
): void {
  const { width, height } = turnedSize(image, turns);
  context.save();
  context.imageSmoothingQuality = "high";
  context.translate(x + (width * scale) / 2, y + (height * scale) / 2);
  context.rotate((turns * Math.PI) / 2);
  context.scale(scale, scale);
  context.drawImage(image, -image.width / 2, -image.height / 2);
  context.restore();
}
