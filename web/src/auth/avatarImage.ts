import { translate } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { animatedImage, withinAnimatedLimits } from "./animatedImage.ts";

/** Edge length of uploaded avatars; shown at most at 96 CSS px (×2 for HiDPI). */
export const AVATAR_SIZE = 256;
/** Uploaded banners: 3:1, shown at most ~480 CSS px wide on profile cards. */
export const BANNER_WIDTH = 960;
export const BANNER_HEIGHT = 320;
/** Refuse absurd inputs before decoding them. */
export const AVATAR_INPUT_MAX = 20 * 1024 * 1024;

/**
 * What a picked image becomes: its size in pixels, the shape it is shown
 * in (the crop dialog's mask) and whether transparency is flattened.
 */
export type CropTarget = {
  width: number;
  height: number;
  shape: "round" | "rounded" | "rect";
  /** Transparent parts become black, so the fallback is JPEG. */
  opaque: boolean;
};

export const AVATAR_TARGET: CropTarget = {
  width: AVATAR_SIZE,
  height: AVATAR_SIZE,
  shape: "round",
  opaque: false,
};
/** Always opaque, so the fallback is JPEG and stays far below the API's 1 MiB. */
export const BANNER_TARGET: CropTarget = {
  width: BANNER_WIDTH,
  height: BANNER_HEIGHT,
  shape: "rect",
  opaque: true,
};
export const SERVER_ICON_TARGET: CropTarget = {
  width: AVATAR_SIZE,
  height: AVATAR_SIZE,
  shape: "rounded",
  opaque: false,
};

/** A rectangle of the source image, in source pixels. */
export type CropRect = { x: number; y: number; width: number; height: number };

/**
 * Where the crop sits: `zoom` in [ZOOM_MIN, ZOOM_MAX] (1 fills the target
 * with the centred crop), `cx`/`cy` the crop's centre in source pixels.
 */
export type CropView = { zoom: number; cx: number; cy: number };

export const ZOOM_MIN = 1;
export const ZOOM_MAX = 4;

/** Zoom 1, centred: the crop of a picture nobody adjusted. */
export function defaultView(
  sourceWidth: number,
  sourceHeight: number,
): CropView {
  return { zoom: 1, cx: sourceWidth / 2, cy: sourceHeight / 2 };
}

/**
 * The source rectangle `view` shows with the target's aspect ratio, zoomed
 * at most `zoomMax` times. It always lies inside the source, whatever the
 * view says.
 */
export function cropRect(
  sourceWidth: number,
  sourceHeight: number,
  targetWidth: number,
  targetHeight: number,
  view: CropView = defaultView(sourceWidth, sourceHeight),
  zoomMax = ZOOM_MAX,
): CropRect {
  const fullWidth = Math.min(
    sourceWidth,
    (sourceHeight * targetWidth) / targetHeight,
  );
  const fullHeight = (fullWidth * targetHeight) / targetWidth;
  const zoom = clamp(view.zoom, ZOOM_MIN, zoomMax);
  const width = fullWidth / zoom;
  const height = fullHeight / zoom;
  return {
    x: clamp(view.cx - width / 2, 0, sourceWidth - width),
    y: clamp(view.cy - height / 2, 0, sourceHeight - height),
    width,
    height,
  };
}

/** `view` with its zoom clamped and its centre where the crop really is. */
export function normaliseView(
  sourceWidth: number,
  sourceHeight: number,
  targetWidth: number,
  targetHeight: number,
  view: CropView,
): CropView {
  const rect = cropRect(
    sourceWidth,
    sourceHeight,
    targetWidth,
    targetHeight,
    view,
  );
  return {
    zoom: clamp(view.zoom, ZOOM_MIN, ZOOM_MAX),
    cx: rect.x + rect.width / 2,
    cy: rect.y + rect.height / 2,
  };
}

export function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), max);
}

/**
 * Decodes a picked file, upright as its EXIF orientation says; an animated
 * GIF keeps its first frame. Throws `AvatarImageError` for a file over
 * `AVATAR_INPUT_MAX` (without decoding it) or one the browser cannot read.
 */
export async function loadImage(file: Blob): Promise<ImageBitmap> {
  if (file.size > AVATAR_INPUT_MAX) throw new AvatarImageError("too_large");
  return decodeImage(file);
}

/** `loadImage` for a file of any size. */
export async function decodeImage(file: Blob): Promise<ImageBitmap> {
  try {
    return await createImageBitmap(file, { imageOrientation: "from-image" });
  } catch {
    throw new AvatarImageError("unreadable");
  }
}

/**
 * A picked avatar file (GEL-330). A still picture is decoded for the crop
 * dialog. An animated GIF or WebP is never cropped: it is sent as it is
 * when it `fits` the API's limits, otherwise only its first frame can be
 * used.
 */
export type PickedAvatar =
  | { kind: "still"; image: ImageBitmap }
  | { kind: "animated"; file: Blob; fits: boolean };

/** Tells a picked avatar file apart; throws like `loadImage`. */
export async function pickAvatar(file: Blob): Promise<PickedAvatar> {
  if (file.size > AVATAR_INPUT_MAX) throw new AvatarImageError("too_large");
  const animation = animatedImage(new Uint8Array(await file.arrayBuffer()));
  if (animation)
    return {
      kind: "animated",
      file,
      fits: withinAnimatedLimits(animation, file.size),
    };
  return { kind: "still", image: await loadImage(file) };
}

/**
 * Draws `rect` of `image` at the target's size (smaller pictures are
 * enlarged) and encodes it: WebP where the browser can, otherwise JPEG, or
 * PNG when the picture has transparency.
 */
export async function renderCrop(
  image: ImageBitmap,
  rect: CropRect,
  target: CropTarget,
): Promise<Blob> {
  const canvas = document.createElement("canvas");
  canvas.width = target.width;
  canvas.height = target.height;
  const context = canvas.getContext("2d");
  if (!context || rect.width === 0 || rect.height === 0)
    throw new AvatarImageError("unreadable");
  if (target.opaque) {
    context.fillStyle = "#000";
    context.fillRect(0, 0, target.width, target.height);
  }
  context.imageSmoothingQuality = "high";
  context.drawImage(
    image,
    rect.x,
    rect.y,
    rect.width,
    rect.height,
    0,
    0,
    target.width,
    target.height,
  );
  const encoded = await encodeCanvas(canvas, context);
  if (!encoded) throw new AvatarImageError("unreadable");
  return encoded;
}

/** The drawn picture as a small file; null when it cannot be encoded. */
export async function encodeCanvas(
  canvas: HTMLCanvasElement,
  context: CanvasRenderingContext2D,
): Promise<Blob | null> {
  const webp = await toBlob(canvas, "image/webp", 0.85);
  if (webp?.type === "image/webp") return webp;
  // No WebP encoder (Safari, WebKitGTK in the Linux app): lossless PNG is
  // several times larger, so only keep it where transparency needs it.
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  if (fallbackType(pixels) === "image/jpeg") {
    const jpeg = await toBlob(canvas, "image/jpeg", 0.85);
    if (jpeg?.type === "image/jpeg") return jpeg;
  }
  return toBlob(canvas, "image/png");
}

/**
 * Format when WebP is unavailable: JPEG unless a pixel is not fully
 * opaque (RGBA bytes, as from `getImageData`).
 */
export function fallbackType(
  rgba: ArrayLike<number>,
): "image/jpeg" | "image/png" {
  for (let alpha = 3; alpha < rgba.length; alpha += 4) {
    if (rgba[alpha] !== 255) return "image/png";
  }
  return "image/jpeg";
}

/** PNG where the browser cannot encode `type`; null where it could not draw
 *  the canvas at all, such as one too large for it. */
export function toBlob(
  canvas: HTMLCanvasElement,
  type: string,
  quality?: number,
): Promise<Blob | null> {
  return new Promise((resolve) => canvas.toBlob(resolve, type, quality));
}

export class AvatarImageError extends Error {
  constructor(readonly reason: "too_large" | "unreadable") {
    super(reason);
    this.name = "AvatarImageError";
  }
}

export function avatarImageMessage(error: AvatarImageError): string {
  return error.reason === "too_large"
    ? translate(auth, "avatarImage.tooLarge")
    : translate(auth, "avatarImage.unreadable");
}
