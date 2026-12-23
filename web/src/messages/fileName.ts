// The name a file not sent yet goes out under (GEL-307), by the very File
// as altText.ts: a `File` cannot be renamed, and a copy under another name
// would lose its alt text and its upload.

import { FILENAME_MAX, inferContentType } from "./rules.ts";

const names = new WeakMap<File, string>();

export function fileNameOf(file: File): string {
  return names.get(file) ?? file.name;
}

export function setFileName(file: File, name: string): void {
  names.set(file, name);
}

/** Control characters, and those that turn the reading direction and would
 *  hide the real extension: the server refuses or drops them. */
const HIDDEN = /[\p{Cc}\u202a-\u202e\u2066-\u2069]/gu;

/** The extension with its dot, "" without one: short, with a letter ("v1.2"
 *  has none) and after a name (".gitignore" has none). */
export function extensionOf(name: string): string {
  return /^.+?((?:\.tar)?\.(?=\d*[a-z])[a-z\d]{1,10})$/is.exec(name)?.[1] ?? "";
}

/** `name`, given to `from`, for a file that takes its place: with that
 *  file's extension where it is of another type. */
export function nameFor(name: string, from: File, to: File): string {
  if (inferContentType(from) === inferContentType(to)) return name;
  const stem = name.slice(0, name.length - extensionOf(name).length);
  return stem + extensionOf(to.name);
}

export type TypedName = { name: string } | { error: "required" | "too_long" };

/** What becomes of the name typed for a file called `current`. Without an
 *  extension it keeps the current one; another one is the person's choice. */
export function typedName(current: string, typed: string): TypedName {
  const plain = typed.replace(HIDDEN, "");
  const cut = Math.max(plain.lastIndexOf("/"), plain.lastIndexOf("\\")) + 1;
  let name = plain.slice(cut).trim();
  const extension = extensionOf(current);
  if (extension && name !== extension && !extensionOf(name)) {
    const stem = name.replace(/[.\s]+$/, "");
    name = stem && stem + extension;
  }
  if (["", ".", "..", extension].includes(name)) return { error: "required" };
  if ([...name].length > FILENAME_MAX) return { error: "too_long" };
  return { name };
}
