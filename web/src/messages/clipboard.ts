// Files pasted or dropped into the composer. Screenshots arrive as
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

const EXT: Record<string, string> = {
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

function named(file: File, now: Date): File {
  if (file.name.trim()) return file;
  const stamp = now
    .toISOString()
    .slice(0, 19)
    .replace(/[-:]/g, "")
    .replace("T", "-");
  const ext = EXT[file.type] ?? "bin";
  const name = translate(chat, "composer.pastedImageName", { stamp });
  return new File([file], `${name}.${ext}`, {
    type: file.type,
    lastModified: file.lastModified,
  });
}
