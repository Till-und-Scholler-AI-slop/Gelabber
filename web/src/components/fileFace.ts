// What a file shows of itself, in a message and among what was shared.

import { useState } from "react";

import { useSpoilersShown } from "../messages/spoilers.ts";
import type { Attachment } from "../messages/types.ts";

export type Covers = {
  /** Whether the file is a spoiler not yet revealed (GEL-112). */
  isCovered: (file: Attachment) => boolean;
  onReveal: (files: readonly Attachment[]) => void;
};

/** A reveal lasts as long as the message is on the page. */
export function useCovers(): Covers {
  const spoilersShown = useSpoilersShown();
  const [revealed, setRevealed] = useState<readonly string[]>([]);
  return {
    isCovered: (file) =>
      Boolean(file.spoiler) && !spoilersShown && !revealed.includes(file.id),
    onReveal: (files) =>
      setRevealed((before) => [...before, ...files.map((file) => file.id)]),
  };
}

/** Whether this browser may play the type; "" means it certainly cannot
 *  (QuickTime on Linux, for one). A file it then fails on falls back too. */
export function playable(kind: "video" | "audio", type: string): boolean {
  try {
    return document.createElement(kind).canPlayType(type) !== "";
  } catch {
    return false;
  }
}
