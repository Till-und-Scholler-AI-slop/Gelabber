// Pictures changed before they are sent (GEL-345): cropped and turned by
// hand, or made smaller to save data. Either makes a new File in the draft;
// nothing of it is stored.

import { isAnimated } from "../auth/animatedImage.ts";
import {
  AvatarImageError,
  decodeImage,
  fallbackType,
  toBlob,
} from "../auth/avatarImage.ts";
import { altTextOf, setAltText } from "./altText.ts";
import { extensionOf, fileNameOf, nameFor, setFileName } from "./fileName.ts";
import {
  drawTurned,
  fitWithin,
  isUntouched,
  turnedSize,
  wholePixels,
  type PictureEdit,
} from "./pictureCrop.ts";
import { inferContentType } from "./rules.ts";
import { isSpoiler, setSpoiler } from "./spoilers.ts";

/** The longer side of a picture sent with less data. */
const SAVER_SIDE = 2048;
const SAVER_QUALITY = 0.8;
const EDIT_QUALITY = 0.92;
/** What Safari on iPhones and iPads draws at most, in pixels. */
const SMALL_CANVAS = 4096 * 4096;

/** The types an edited picture keeps, with their extensions. */
const EXTENSIONS: Record<string, string> = {
  "image/jpeg": ".jpg",
  "image/png": ".png",
  "image/webp": ".webp",
};
/** Edited where the browser can open them, and a JPEG from then on. */
const HEIC = ["image/heic", "image/heif"];

/** What an edited picture was made from. */
const edits = new WeakMap<File, { original: File; edit: PictureEdit }>();
const shrunk = new WeakSet<File>();

const bytesOf = async (file: File) => new Uint8Array(await file.arrayBuffer());

function fileOf(blob: Blob, original: File): File {
  const same = inferContentType(original) === blob.type;
  const stem = original.name.slice(
    0,
    original.name.length - extensionOf(original.name).length,
  );
  return new File(
    [blob],
    same ? original.name : stem + (EXTENSIONS[blob.type] ?? ""),
    { type: blob.type, lastModified: original.lastModified },
  );
}

/** Whether the editor opens `file`: a still JPEG, PNG or WebP, or a HEIC
 *  photo this browser can read. */
export async function isEditable(file: File): Promise<boolean> {
  const type = inferContentType(file);
  const heic = HEIC.includes(type);
  if (!heic && !Object.hasOwn(EXTENSIONS, type)) return false;
  try {
    if (isAnimated(await bytesOf(file))) return false;
    if (heic) (await decodeImage(file)).close();
    return true;
  } catch {
    return false;
  }
}

/** The picture the editor shows for `file`, always the original, and what
 *  was done to it so far. */
export async function openPicture(
  file: File,
): Promise<{ image: ImageBitmap; edit: PictureEdit | null }> {
  const known = edits.get(file);
  return {
    image: await decodeImage(known?.original ?? file),
    edit: known?.edit ?? null,
  };
}

/** `file` with `edit` done to its original, `image`; the original itself
 *  where the edit changes nothing. */
export async function editPicture(
  file: File,
  image: ImageBitmap,
  edit: PictureEdit,
): Promise<File> {
  const original = edits.get(file)?.original ?? file;
  if (isUntouched(image, edit)) return original;
  const type = inferContentType(original);
  const blob = await cutOut(
    image,
    edit,
    Object.hasOwn(EXTENSIONS, type) ? type : "image/jpeg",
    shrunk.has(original) ? SAVER_QUALITY : EDIT_QUALITY,
  );
  if (!blob) throw new AvatarImageError("unreadable");
  const edited = fileOf(blob, original);
  edits.set(edited, { original, edit });
  return edited;
}

async function cutOut(
  image: ImageBitmap,
  { turns, crop }: PictureEdit,
  type: string,
  quality: number,
): Promise<Blob | null> {
  const part = wholePixels(turnedSize(image, turns), crop);
  const draw = async (scale: number) => {
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.floor(part.width * scale));
    canvas.height = Math.max(1, Math.floor(part.height * scale));
    const context = canvas.getContext("2d");
    if (!context) return null;
    drawTurned(context, image, turns, -part.x * scale, -part.y * scale, scale);
    const blob = await toBlob(canvas, type, quality);
    if (!blob || blob.type === type) return blob;
    // No WebP encoder (Safari): PNG only where transparency needs it.
    const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
    return fallbackType(data) === "image/jpeg"
      ? toBlob(canvas, "image/jpeg", quality)
      : blob;
  };
  const scale = Math.sqrt(SMALL_CANVAS / (part.width * part.height));
  return (await draw(1)) ?? (scale < 1 ? draw(scale) : null);
}

/** `file` at most `SAVER_SIDE` wide and high; `file` itself where it is no
 *  still picture this browser can read, or would not get smaller. */
export async function shrinkPicture(file: File): Promise<File> {
  if (!inferContentType(file).startsWith("image/")) return file;
  let image: ImageBitmap | undefined;
  try {
    if (isAnimated(await bytesOf(file))) return file;
    image = await decodeImage(file);
    const canvas = document.createElement("canvas");
    const { width, height } = fitWithin(image, SAVER_SIDE);
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d");
    if (!context) return file;
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, width, height);
    const { data } = context.getImageData(0, 0, width, height);
    const opaque = fallbackType(data) === "image/jpeg";
    const blob = await toBlob(
      canvas,
      opaque ? "image/jpeg" : "image/webp",
      SAVER_QUALITY,
    );
    if (!blob || blob.size >= file.size) return file;
    const smaller = fileOf(blob, file);
    shrunk.add(smaller);
    return smaller;
  } catch {
    return file;
  } finally {
    image?.close();
  }
}

/** Gives `to`, which takes the place of `from`, its name, alt text and
 *  spoiler mark. */
export function moveMarks(from: File, to: File): void {
  setFileName(to, nameFor(fileNameOf(from), from, to));
  setAltText(to, altTextOf(from) ?? "");
  setSpoiler(to, isSpoiler(from));
}
