import { useState } from "react";

import { ApiError } from "../api/client.ts";

/**
 * The two-factor code of a step that asks for one only while two-factor
 * sign-in is on (GEL-258). `on` is what this tab knows; `noteError` also
 * shows the field once the server asked, because it was turned on
 * elsewhere meanwhile.
 */
export function useStepUpCode(on: boolean) {
  const [value, setValue] = useState("");
  const [asked, setAsked] = useState(false);
  const shown = on || asked;
  return {
    shown,
    value,
    setValue,
    /** What the request sends; nothing while no code is asked. */
    sent: shown ? value.trim() : undefined,
    missing: shown && value.trim() === "",
    noteError: (error: unknown) => {
      if (error instanceof ApiError && error.fields.code) setAsked(true);
    },
    reset: () => setValue(""),
  };
}
