// A server or conversation the address names that the API calls gone
// (not_found, forbidden): one the viewer had, which they left, were removed
// from or that was deleted; or one they never had, opened from a link
// (GEL-310). Settled when it first reads as gone, so forgetting a lost
// place on the way out does not turn it into "no access".

import { useState } from "react";

export type Gone = "lost" | "noAccess";

/** `had`: the viewer has `id` in a list or a detail read before. Until
 * `listRead`, not having it there says nothing yet. */
export function useGonePlace(
  id: string,
  gone: boolean,
  had: boolean,
  listRead: boolean,
): Gone | null {
  const [settled, setSettled] = useState<{ id: string; kind: Gone } | null>(
    null,
  );
  const kind = settled?.id === id ? settled.kind : null;
  if (!gone) return null;
  if (kind === null && (had || listRead)) {
    const next = had ? "lost" : "noAccess";
    setSettled({ id, kind: next });
    return next;
  }
  return kind;
}
