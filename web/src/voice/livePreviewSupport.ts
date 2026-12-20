// Whether the server takes preview images of Lives (GEL-222): its last `ok`
// frame says so. A v0.25 server has no route for them: nothing is offered,
// sent or asked for there (remove in v0.27).

import { create } from "zustand";

export const useLivePreviewSupport = create<{ supported: boolean }>(() => ({
  supported: false,
}));

/** Takes `lp` of an `ok` frame as the server sent it. */
export function reportLivePreviews(value: unknown): void {
  const supported = value === true;
  if (useLivePreviewSupport.getState().supported !== supported)
    useLivePreviewSupport.setState({ supported });
}
