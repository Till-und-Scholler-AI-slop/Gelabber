import { useState } from "react";

import { suggestUsername } from "./username.ts";

/**
 * The name and username of an account that is being created. The username
 * follows the suggestion for the name until someone edits it; emptied, it
 * follows again with the next change of the name.
 */
export function useSuggestedUsername(initialName = "") {
  const [name, setNameOnly] = useState(initialName);
  const [edited, setEdited] = useState<string | null>(null);
  return {
    name,
    setName: (value: string) => {
      setNameOnly(value);
      setEdited((current) => current || null);
    },
    username: edited ?? suggestUsername(name),
    setUsername: (value: string) => setEdited(value),
  };
}
