// What a finger rests on in a message, for the entries the message's sheet
// then starts with (GEL-343).

import { gifMediaUrl } from "../gifs/api.ts";
import { hostOf, linkFileName } from "../messages/previews.ts";
import { asGif, asPreviewList, type Message } from "../messages/types.ts";
import type { ActionImage } from "./imageActions.ts";
import { lightboxImage } from "./lightboxImage.ts";

/** Both for a link preview's picture, which stands for its link. */
export type Pressed = { image?: ActionImage; link?: string };

/** `data-picture` around a picture: its attachment's id, or the address a
 * GIF or a link preview gives for it. */
const pictureAt = (target: Element) =>
  target.closest<HTMLElement>("[data-picture]")?.dataset.picture;

export function attachedPicture(
  target: Element,
  message: Message,
): ActionImage | undefined {
  const id = pictureAt(target);
  const attachment = message.attachments?.find((file) => file.id === id);
  return attachment && lightboxImage(attachment);
}

export function pressedOn(target: Element, message: Message): Pressed {
  const picture = pictureAt(target);
  if (picture === undefined)
    return {
      // A file's own link saves it: it is no address to pass on.
      link: target.closest<HTMLAnchorElement>("a[href]:not([download])")?.href,
    };
  const gif = asGif(message.gif);
  if (gif?.url === picture)
    return {
      image: {
        id: gif.slug,
        src: gifMediaUrl(gif.url),
        filename: gif.title || gif.slug,
        download: gifMediaUrl(gif.url),
        address: gif.url,
      },
    };
  const preview = asPreviewList(message.previews).find((card) =>
    [card.image, ...(card.more_images ?? [])].some(
      (image) => image?.url === picture,
    ),
  );
  if (preview)
    return {
      image: {
        id: picture,
        src: picture,
        // Without a dot, for the browser to add the picture's ending.
        filename:
          (preview.kind === "image" && linkFileName(preview.url)) ||
          hostOf(preview.url).replaceAll(".", "-"),
        download: picture,
      },
      link: preview.url,
    };
  return { image: attachedPicture(target, message) };
}
