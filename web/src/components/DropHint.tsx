// Files dragged over a part of the app that does not take them (GEL-307):
// where to drop them instead, and a notice when they were dropped anyway.

import { useEffect, useState } from "react";

import { carriesFiles } from "../messages/clipboard.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { notify } from "./toasts.ts";
import "./dropHint.css";

/** Into the browser's top layer: an open dialog would cover it. */
const overDialogs = (hint: HTMLElement | null) => hint?.showPopover?.();

export function DropHint({ signedIn }: { signedIn: boolean }) {
  const t = useT(chat);
  const [stray, setStray] = useState(false);
  useEffect(() => {
    // A picture dragged from the app itself carries a file too, but nobody
    // means to attach it.
    let own = false;
    const start = () => {
      own = true;
    };
    const end = () => {
      own = false;
      setStray(false);
    };
    // What takes files cancels the event itself (the composer's pane), and
    // the window hears of it last. Any other file would replace the app.
    const taken = (event: DragEvent) => {
      const already = event.defaultPrevented;
      event.preventDefault();
      return already;
    };
    const over = (event: DragEvent) => {
      if (carriesFiles(event.dataTransfer)) setStray(!taken(event) && !own);
    };
    const drop = (event: DragEvent) => {
      const strayed = carriesFiles(event.dataTransfer) && !taken(event) && !own;
      end();
      if (strayed && signedIn) notify(translate(chat, "drop.notAttached"));
    };
    const leave = (event: DragEvent) => {
      // Without a next element the drag left the window, or was given up.
      if (event.relatedTarget === null) setStray(false);
    };
    window.addEventListener("dragstart", start);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    window.addEventListener("dragleave", leave);
    window.addEventListener("dragend", end);
    return () => {
      window.removeEventListener("dragstart", start);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("dragend", end);
    };
  }, [signedIn]);
  return signedIn && stray ? (
    <p
      ref={overDialogs}
      popover="manual"
      className="gel-drop-hint"
      aria-hidden="true"
    >
      {t("drop.hint")}
    </p>
  ) : null;
}
