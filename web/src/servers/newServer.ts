import { useState } from "react";

/** The API's ids of two starter layouts (`backend/api/src/i18n/layouts.rs`):
 * the one chosen first, and the usual channels, `#allgemein` and a voice
 * channel, which stand in for a choice. */
export const FRIENDS_LAYOUT = "friends";
export const EMPTY_LAYOUT = "empty";

/** What was entered for a server that does not exist yet. */
export function useNewServer() {
  const [name, setName] = useState("");
  const [layout, setLayout] = useState(FRIENDS_LAYOUT);
  return {
    name,
    setName,
    /** The id of the starter layout it begins with. */
    layout,
    setLayout,
    dirty: name !== "",
    clear: () => {
      setName("");
      setLayout(FRIENDS_LAYOUT);
    },
  };
}

export type NewServer = ReturnType<typeof useNewServer>;
