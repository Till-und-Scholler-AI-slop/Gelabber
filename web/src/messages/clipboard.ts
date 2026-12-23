// Pictures copied out of the app, and files pasted or dropped into the
// composer. Screenshots arrive as
// clipboard items, copied files as `files`; WebKit may leave the name empty.
// Office apps put a picture of the selection next to its text: on paste, text
// wins then.

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

type TransferItem = {
  kind: string;
  getAsFile(): File | null;
  /** A drop's entry, which says whether it is a folder. */
  webkitGetAsEntry?(): { isDirectory: boolean } | null;
};

type ClipboardFiles = {
  getData?(format: string): string;
  files?: ArrayLike<File> | null;
  items?: ArrayLike<TransferItem> | null;
};

export const PICTURE_ENDINGS: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/gif": "gif",
  "image/webp": "webp",
};

/** The pasted files, none when the paste carries text. */
export function pastedFiles(
  data: ClipboardFiles | null | undefined,
  now = new Date(),
): File[] {
  if (!data || data.getData?.("text/plain").trim()) return [];
  let files = Array.from(data.files ?? []);
  if (files.length === 0)
    files = Array.from(data.items ?? [])
      .filter((item) => item.kind === "file")
      .map((item) => item.getAsFile())
      .filter((file): file is File => file !== null);
  return files.map((file) => named(file, now));
}

/** The dropped files, and how many folders came with them. A drag of text
 *  or links carries neither. A folder arrives as a file with no type and
 *  no readable bytes; only its item's entry tells it apart (GEL-227). */
export function droppedFiles(
  data: ClipboardFiles | null | undefined,
  now = new Date(),
): { files: File[]; folders: number } {
  const items = Array.from(data?.items ?? []).filter(
    (item) => item.kind === "file",
  );
  if (items.length === 0)
    return {
      files: Array.from(data?.files ?? []).map((file) => named(file, now)),
      folders: 0,
    };
  const files: File[] = [];
  let folders = 0;
  for (const item of items) {
    if (item.webkitGetAsEntry?.()?.isDirectory) {
      folders += 1;
      continue;
    }
    const file = item.getAsFile();
    if (file) files.push(named(file, now));
  }
  return { files, folders };
}

/** Whether a drag carries files, readable before the drop. */
export function carriesFiles(
  data: { types?: ArrayLike<string> } | null | undefined,
): boolean {
  return Array.from(data?.types ?? []).includes("Files");
}

/** Whether this browser takes pictures on its clipboard: not outside a
 *  secure context, nor Firefox before 127. */
export function canCopyImages(): boolean {
  return (
    typeof ClipboardItem !== "undefined" &&
    typeof navigator.clipboard?.write === "function"
  );
}

/** Puts the picture at `src` on the clipboard; false when that failed. */
export async function copyImage(src: string): Promise<boolean> {
  try {
    // The item takes the promise: Safari refuses a write that only starts
    // once the picture is here, after the click.
    await navigator.clipboard.write([
      new ClipboardItem({ "image/png": fetchPng(src) }),
    ]);
    return true;
  } catch {
    return false;
  }
}

/** PNG is the only picture type every browser's clipboard takes. An
 *  animation becomes its first frame. */
async function fetchPng(src: string): Promise<Blob> {
  const response = await fetch(src, { credentials: "same-origin" });
  if (!response.ok) throw new Error(String(response.status));
  const original = await response.blob();
  if (original.type === "image/png") return original;
  const bitmap = await createImageBitmap(original);
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
  bitmap.close();
  return new Promise((resolve, reject) =>
    canvas.toBlob(
      (png) => (png ? resolve(png) : reject(new Error("no picture"))),
      "image/png",
    ),
  );
}

function named(file: File, now: Date): File {
  if (file.name.trim()) return file;
  const stamp = now
    .toISOString()
    .slice(0, 19)
    .replace(/[-:]/g, "")
    .replace("T", "-");
  const ext = PICTURE_ENDINGS[file.type] ?? "bin";
  const name = translate(chat, "composer.pastedImageName", { stamp });
  return new File([file], `${name}.${ext}`, {
    type: file.type,
    lastModified: file.lastModified,
  });
}
