// What the message menu and the viewer both do with a picture (GEL-132).

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { canCopyImages, copyImage } from "../messages/clipboard.ts";
import { copyText } from "../servers/clipboard.ts";
import type { LightboxImage } from "./ImageLightbox.tsx";

/** What copying came to: a toast for the menu, a line of its own in the
 *  viewer, which covers the toasts. */
export type Copied = { text: string; failed: boolean };

/** What is offered for one picture; a missing entry is not offered. */
export type ImageActions = {
  copy?: () => Promise<Copied>;
  copyLink?: () => Promise<Copied>;
  open?: () => void;
  save?: () => void;
};

/** Tabs exist outside the installed web app. */
export function hasTabs(): boolean {
  try {
    return !window.matchMedia("(display-mode: standalone)").matches;
  } catch {
    return true;
  }
}

export function imageActions(image: LightboxImage): ImageActions {
  const { open, download } = image;
  return {
    copy:
      !image.video && canCopyImages()
        ? async () =>
            (await copyImage(image.full ?? image.src))
              ? { text: translate(chat, "image.copied"), failed: false }
              : { text: translate(chat, "image.copyFailed"), failed: true }
        : undefined,
    copyLink: open
      ? async () =>
          (await copyText(new URL(open, location.origin).href))
            ? { text: translate(chat, "link.copied"), failed: false }
            : { text: translate(chat, "link.copyFailed"), failed: true }
      : undefined,
    open:
      open && hasTabs()
        ? () => void window.open(open, "_blank", "noreferrer")
        : undefined,
    save: download
      ? () => {
          const link = document.createElement("a");
          link.href = download;
          link.download = image.filename;
          link.click();
        }
      : undefined,
  };
}
