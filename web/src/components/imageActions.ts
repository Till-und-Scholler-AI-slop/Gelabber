// What the message menu and the viewer both do with a picture (GEL-132).

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import {
  canCopyImages,
  copyImage,
  PICTURE_ENDINGS,
} from "../messages/clipboard.ts";
import { canShare, copyText } from "../servers/clipboard.ts";
import type { LightboxImage } from "./ImageLightbox.tsx";

/** `address`: a public one, which a GIF from the search has. An attachment's
 *  own (`open`) works for the conversation's members only. */
export type ActionImage = LightboxImage & { address?: string };

/** What copying came to: a toast for the menu, a line of its own in the
 *  viewer, which covers the toasts. */
export type Copied = { text: string; failed: boolean };

/** What is offered for one picture; a missing entry is not offered. */
export type ImageActions = {
  copy?: () => Promise<Copied>;
  copyLink?: () => Promise<Copied>;
  open?: () => void;
  save?: () => void;
  share?: Share;
};

/** What sharing came to. `again`: the browser wants a new tap, as loading
 *  the picture took too long after the first; the next call shares at once. */
export type Shared = "done" | "again" | "failed";
/** Hands the picture to the phone's share sheet (GEL-343). Aborted, it opens
 *  none any more. Keep the function between two taps: it keeps the file. */
export type Share = (signal: AbortSignal) => Promise<Shared>;

/** Tabs exist outside the installed web app. */
export function hasTabs(): boolean {
  try {
    return !window.matchMedia("(display-mode: standalone)").matches;
  } catch {
    return true;
  }
}

async function openShareSheet(data: ShareData): Promise<Shared> {
  try {
    await navigator.share(data);
    return "done";
  } catch (error) {
    const name = error instanceof DOMException ? error.name : "";
    if (name === "AbortError") return "done"; // Closed without sharing.
    return name === "NotAllowedError" ? "again" : "failed";
  }
}

async function pictureFile(
  image: ActionImage,
  signal: AbortSignal,
): Promise<File> {
  const response = await fetch(image.full ?? image.src, {
    credentials: "same-origin",
    signal,
  });
  if (!response.ok) throw new Error(String(response.status));
  const blob = await response.blob();
  // Browsers refuse a file whose ending is not a picture's.
  const ending = PICTURE_ENDINGS[blob.type];
  const named =
    !ending ||
    image.filename
      .toLowerCase()
      .replace(/\.jpeg$/, ".jpg")
      .endsWith(`.${ending}`);
  return new File(
    [blob],
    named ? image.filename : `${image.filename}.${ending}`,
    { type: blob.type },
  );
}

/** Sharing the file, where the browser shares files; else a public address. */
function shareOf(image: ActionImage): Share | undefined {
  if (!canShare()) return undefined;
  const { address } = image;
  const example = new File([], "bild.png", { type: "image/png" });
  if (!navigator.canShare?.({ files: [example] }))
    return address ? () => openShareSheet({ url: address }) : undefined;
  let loaded: File | undefined;
  return async (signal) => {
    const atOnce = loaded !== undefined;
    try {
      loaded ??= await pictureFile(image, signal);
    } catch {
      return "failed";
    }
    if (signal.aborted) return "done";
    const shared = await openShareSheet({ files: [loaded] });
    // Refused right after a tap: another one changes nothing.
    return atOnce && shared === "again" ? "failed" : shared;
  };
}

export function imageActions(image: ActionImage): ImageActions {
  const { open, download } = image;
  const address =
    image.address ?? (open && new URL(open, location.origin).href);
  return {
    copy:
      !image.video && canCopyImages()
        ? async () =>
            (await copyImage(image.full ?? image.src))
              ? { text: translate(chat, "image.copied"), failed: false }
              : { text: translate(chat, "image.copyFailed"), failed: true }
        : undefined,
    copyLink: address
      ? async () =>
          (await copyText(address))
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
    share: image.video ? undefined : shareOf(image),
  };
}
