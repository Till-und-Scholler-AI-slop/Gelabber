import { parseMessage } from "./markdown.ts";
import type { LinkPreview } from "./types.ts";

/** The file name a link ends in, decoded and trimmed; undefined without
 *  one, or when its escapes are broken or not valid UTF-8. */
export function linkFileName(url: string): string | undefined {
  try {
    const segments = new URL(url).pathname.split("/").filter(Boolean);
    const last = segments.at(-1);
    return last ? decodeURIComponent(last).trim() || undefined : undefined;
  } catch {
    return undefined;
  }
}

/** A link's host without `www.`, or the whole address when it has none. */
export function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** Whether the message is only the address of its one picture preview
 *  (GEL-159): the picture then stands for it, as an uploaded image does.
 *  Anything else around the link, a suppressed `<link>` or a spoiler keeps
 *  the text. The native app decides the same (`hides_link_text`). */
export function hidesLinkText(
  content: string,
  previews: LinkPreview[],
): boolean {
  if (previews.length !== 1 || previews[0].kind !== "image") return false;
  const text = content.trim();
  const blocks = parseMessage(text);
  if (blocks.length !== 1 || blocks[0].type !== "paragraph") return false;
  const [only, ...rest] = blocks[0].children;
  return (
    rest.length === 0 &&
    only?.type === "link" &&
    !only.suppressed &&
    only.text === text
  );
}
