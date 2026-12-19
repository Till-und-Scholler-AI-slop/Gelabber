import { createContext } from "react";

import type { Attachment, Message } from "../messages/types.ts";
import type { LightboxImage } from "./ImageLightbox.tsx";

/** A text attachment with its whole text, loaded already. */
export type TextFile = { attachment: Attachment; text: string };

/** What the viewer shows at full size: a picture or video, or a text file
 * (GEL-128).
 * `gallery`: every picture of the message, to step through (#574). `from`:
 * the message, which each row adds to a picture opened inside it. */
export type Viewed =
  | {
      image: LightboxImage;
      gallery?: LightboxImage[];
      from?: Pick<Message, "id" | "author" | "created_at">;
    }
  | { file: TextFile };

// Opens the one viewer of the pane. It lives outside the virtual rows: a
// row scrolled out of the overscan unmounts, and would close it with it.
export const OpenViewer = createContext<(viewed: Viewed) => void>(() => {});
