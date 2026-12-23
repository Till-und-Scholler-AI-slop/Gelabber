import { useEffect, useRef, useState } from "react";

import type { Share } from "./imageActions.ts";

/**
 * A tap on "Teilen…": loading the picture, then the share sheet. `again`: the
 * browser wants another tap. `onEnd` hears what it came to, unless what asked
 * for it is gone by then, which calls the sharing off.
 */
export function useSharing(
  share: Share,
  onEnd: (ended: "done" | "again" | "failed") => void,
): { state: "ready" | "loading" | "again"; run: () => Promise<void> } {
  const [state, setState] = useState<"ready" | "loading" | "again">("ready");
  const sharing = useRef<AbortController | null>(null);
  useEffect(() => {
    const running = sharing;
    return () => running.current?.abort();
  }, []);
  const run = async () => {
    if (state === "loading") return;
    const { signal } = (sharing.current = new AbortController());
    setState("loading");
    const shared = await share(signal);
    if (signal.aborted) return;
    setState(shared === "again" ? "again" : "ready");
    onEnd(shared);
  };
  return { state, run };
}
