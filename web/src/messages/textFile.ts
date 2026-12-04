// A text too long for one message, sent as a file instead (GEL-185).

import { validateContent } from "./rules.ts";

export const TEXT_FILE_NAME = "message.txt";

/** `text` with every line break as "\n", as a text field holds it. */
export function plainLineBreaks(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

/** `text` as a file to attach: UTF-8, line breaks as "\n", type text/plain. */
export function textFile(text: string): File {
  return new File([plainLineBreaks(text)], TEXT_FILE_NAME, {
    type: "text/plain",
  });
}

/** Whether `pasted` over the selection `start..end` of `draft` gives a text
 *  over the message limit. */
export function pasteTooLong(
  draft: string,
  start: number,
  end: number,
  pasted: string,
): boolean {
  const next = draft.slice(0, start) + pasted + draft.slice(end);
  return validateContent(next) === "too_long";
}
