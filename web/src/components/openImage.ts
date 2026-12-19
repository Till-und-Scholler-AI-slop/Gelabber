import { createContext } from "react";

import type { Message } from "../messages/types.ts";
import type { LightboxImage } from "./ImageLightbox.tsx";

// Opens the one lightbox of the pane. It lives outside the virtual rows: a
// row scrolled out of the overscan unmounts, and would close it with it.
// `gallery`: every picture of the message, to step through (#574). `from`:
// the message, which each row adds to what opens inside it.
export const OpenImage = createContext<
  (image: LightboxImage, gallery?: LightboxImage[], from?: Message) => void
>(() => {});
