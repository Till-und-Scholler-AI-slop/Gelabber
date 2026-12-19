// A text file's lines for its card in the chat and for the full view
// (GEL-128). The desktop app cuts the same way; both are held to
// textPreview.cases.json.

import type { Token } from "./codeTokens.ts";
import { extensionOf } from "./fileName.ts";
import { isTextType, TEXT_PREVIEW_MAX } from "./rules.ts";
import { plainLineBreaks } from "./textFile.ts";
import type { Attachment } from "./types.ts";

/** Lines a card shows at once, and expanded. */
export const PREVIEW_LINES = 8;
export const EXPANDED_LINES = 100;
/** Characters of a line a card shows: a minified file is a single line. */
const LINE_MAX = 500;

export function hasTextPreview({ content_type, size }: Attachment): boolean {
  return isTextType(content_type) && size <= TEXT_PREVIEW_MAX;
}

/** The lines of `text`; a line break at the end starts no line. */
export function textLines(text: string): string[] {
  const lines = plainLineBreaks(text).split("\n");
  if (lines.length > 1 && lines.at(-1) === "") lines.pop();
  return lines;
}

/** The first `lines` lines of `text`, long ones cut, and how many follow. */
export function previewText(
  text: string,
  lines: number,
): { shown: string; more: number } {
  const all = textLines(text);
  return {
    shown: all.slice(0, lines).map(cutLine).join("\n"),
    more: Math.max(0, all.length - lines),
  };
}

function cutLine(line: string): string {
  // A character is two units at most: no need to take 100 KB apart.
  const start = [...line.slice(0, 2 * LINE_MAX + 1)];
  return start.length > LINE_MAX
    ? `${start.slice(0, LINE_MAX).join("")}…`
    : line;
}

/** The language `codeTokens` colours a file of this name in; one it does
 * not know stays plain. */
export function fileLanguage(filename: string): string {
  return extensionOf(filename).slice(1).toLowerCase();
}

/** The tokens of each line, without the line breaks. */
export function tokenLines(tokens: readonly Token[]): Token[][] {
  const lines: Token[][] = [[]];
  for (const { kind, text } of tokens)
    for (const [n, part] of text.split("\n").entries()) {
      if (n > 0) lines.push([]);
      if (part) lines.at(-1)!.push({ kind, text: part });
    }
  return lines;
}
