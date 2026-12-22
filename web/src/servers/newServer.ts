import { useState } from "react";

/** The cropped picture, ready to upload, and the address that shows it. */
type Picture = { image: Blob; url: string };

/** The starter layout chosen first: `#allgemein` and a voice channel. The
 * API's id for it (`backend/api/src/i18n/layouts.rs`). */
export const EMPTY_LAYOUT = "empty";

/** What was entered for a server that does not exist yet. */
export function useNewServer() {
  const [name, setName] = useState("");
  const [layout, setLayout] = useState(EMPTY_LAYOUT);
  const [picture, show] = useState<Picture | null>(null);
  const setPicture = (image: Blob | null) => {
    if (picture) URL.revokeObjectURL(picture.url);
    show(image && { image, url: URL.createObjectURL(image) });
  };
  return {
    name,
    setName,
    /** The id of the starter layout it begins with. */
    layout,
    setLayout,
    picture,
    setPicture,
    dirty: name !== "" || picture !== null,
    clear: () => {
      setName("");
      setLayout(EMPTY_LAYOUT);
      setPicture(null);
    },
  };
}

export type NewServer = ReturnType<typeof useNewServer>;
