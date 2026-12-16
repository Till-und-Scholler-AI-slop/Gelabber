// A member's timeout in a server (GEL-113): until its end they do not
// write, react or join voice there. The API sends the end, `timeout_until`;
// once it has passed it means nothing, so every view asks here, against
// the server's clock, and renders again when it ends without a refetch.

import { useEffect, useState } from "react";

import { serverNow } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatUntil } from "../i18n/format.ts";

/** The end of the timeout while it lasts, else `null`. */
export function activeTimeout(
  until: string | null | undefined,
  now: number = serverNow(),
): string | null {
  return until && Date.parse(until) > now ? until : null;
}

/** `activeTimeout`, rendering again the moment the timeout ends. */
export function useActiveTimeout(
  until: string | null | undefined,
): string | null {
  const end = activeTimeout(until);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!end) return;
    // A week at most, well within what `setTimeout` holds. A timer that
    // fires a little early renders, finds the end ahead and waits again.
    const timer = window.setTimeout(
      () => setTick((n) => n + 1),
      Date.parse(end) - serverNow(),
    );
    return () => window.clearTimeout(timer);
  }, [end, tick]);
  return end;
}

/** "Du hast eine Auszeit bis 18:30 Uhr.", with the date when not today. */
export function timeoutSentence(end: string): string {
  return translate(servers, "timeout.own", { time: formatUntil(end) });
}
