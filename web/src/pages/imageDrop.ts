// A picture dropped on the profile page's picture or banner block (GEL-326)
// goes the way of one picked with the file chooser.

import { useRef, useState, type DragEvent } from "react";

import { carriesFiles, droppedFiles } from "../messages/clipboard.ts";

/**
 * Whether a drag brings a file from the computer. An image dragged out of
 * a web page, this one included, carries the page's HTML next to its file:
 * that is a link to a picture somewhere else, not a file, and is left alone.
 */
export function carriesLocalFile(
  data: { types?: ArrayLike<string> } | null | undefined,
): boolean {
  return (
    carriesFiles(data) && !Array.from(data?.types ?? []).includes("text/html")
  );
}

/**
 * The handlers that make a block take a dropped file, and whether a file is
 * over it. Of several files only the first counts. `enabled` false: drags
 * pass by, like a click on a disabled upload button.
 */
export function useImageDrop(onFile: (file: File) => void, enabled: boolean) {
  const [over, setOver] = useState(false);
  // enter/leave fire for every child the pointer crosses.
  const depth = useRef(0);
  const takes = (event: DragEvent) =>
    enabled && carriesLocalFile(event.dataTransfer);
  const reset = () => {
    depth.current = 0;
    setOver(false);
  };
  return {
    over: over && enabled,
    handlers: {
      onDragEnter: (event: DragEvent) => {
        if (!takes(event)) return;
        event.preventDefault();
        depth.current += 1;
        setOver(true);
      },
      onDragOver: (event: DragEvent) => {
        if (!takes(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "copy";
      },
      onDragLeave: () => {
        if (depth.current === 0) return;
        depth.current -= 1;
        if (depth.current === 0) setOver(false);
      },
      onDragEnd: reset,
      onDrop: (event: DragEvent) => {
        const taken = takes(event);
        reset();
        if (!taken) return;
        event.preventDefault();
        const [file] = droppedFiles(event.dataTransfer).files;
        if (file) onFile(file);
      },
    },
  };
}
