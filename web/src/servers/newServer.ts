import { useState } from "react";

/** The cropped picture, ready to upload, and the address that shows it. */
type Picture = { image: Blob; url: string };

/** What was entered for a server that does not exist yet. */
export function useNewServer() {
  const [name, setName] = useState("");
  const [picture, show] = useState<Picture | null>(null);
  const setPicture = (image: Blob | null) => {
    if (picture) URL.revokeObjectURL(picture.url);
    show(image && { image, url: URL.createObjectURL(image) });
  };
  return {
    name,
    setName,
    picture,
    setPicture,
    dirty: name !== "" || picture !== null,
    clear: () => {
      setName("");
      setPicture(null);
    },
  };
}

export type NewServer = ReturnType<typeof useNewServer>;
