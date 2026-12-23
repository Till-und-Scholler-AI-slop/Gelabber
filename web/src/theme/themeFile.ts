// Theme files: what Export writes, "Senden an …" sends and a chat shows as a
// card.

import type { Attachment } from "../messages/types.ts";
import {
  importTheme,
  MAX_IMPORT_BYTES,
  type ThemeDefinition,
} from "./model.ts";
import { themeName } from "./presets.ts";

const ENDING = ".gelabber-theme.json";

export function themeFile(theme: ThemeDefinition): File {
  const name = themeName(theme);
  const stem = name.replace(/[^\p{L}\p{N}-]+/gu, "-");
  return new File(
    [JSON.stringify({ ...theme, name }, null, 2)],
    `${stem}${ENDING}`,
    { type: "application/json" },
  );
}

/** Whether a file may be a theme: only then is it read for a card. */
export function namedLikeTheme({
  filename,
  size,
}: Pick<Attachment, "filename" | "size">): boolean {
  return filename.toLowerCase().endsWith(ENDING) && size <= MAX_IMPORT_BYTES;
}

/** The theme in a file's text, or null. */
export function themeIn(text: string): ThemeDefinition | null {
  try {
    return importTheme(text);
  } catch {
    return null;
  }
}
