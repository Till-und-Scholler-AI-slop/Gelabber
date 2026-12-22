// What keeps the caller from writing, reacting and joining voice in a
// server for a while: a timeout (GEL-113), rules they have not accepted
// (GEL-160) or, for a new member, the server's waiting period (GEL-157), in
// this order. The API sends the ends of the timeout and the wait,
// `timeout_until` and `waiting_until`; once one has passed it means nothing,
// so every view asks here, against the server's clock, and renders again
// when it ends without a refetch.

import { useEffect, useState } from "react";

import { serverNow } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatRelative, formatUntil } from "../i18n/format.ts";
import type { Server } from "./types.ts";

/** Why the caller holds back in a server, and until when; the rules hold
 * until they are accepted. */
export type Hold =
  { kind: "timeout" | "waiting"; until: string } | { kind: "rules" };

type HoldSource = Partial<
  Pick<Server, "timeout_until" | "needs_rules" | "waiting_until">
>;

const MINUTE = 60_000;

const running = (until: string | null | undefined, now: number) =>
  until && Date.parse(until) > now ? until : null;

/** The hold that applies now, else `null`. */
export function activeHold(
  source: HoldSource | undefined,
  now: number = serverNow(),
): Hold | null {
  const timeout = running(source?.timeout_until, now);
  if (timeout) return { kind: "timeout", until: timeout };
  if (source?.needs_rules) return { kind: "rules" };
  const waiting = running(source?.waiting_until, now);
  return waiting ? { kind: "waiting", until: waiting } : null;
}

/** `activeHold`, rendering again the moment the hold ends, and while
 * waiting each minute, as its sentence counts down. */
export function useActiveHold(source: HoldSource | undefined): Hold | null {
  const hold = activeHold(source);
  useRenderAt(
    hold && hold.kind !== "rules" ? hold.until : null,
    hold?.kind === "waiting" ? MINUTE : null,
  );
  return hold;
}

/** Renders again at `end` against the server's clock, and with `every`
 * that often before it. */
export function useRenderAt(end: string | null, every: number | null = null) {
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!end) return;
    // A week at most, well within what `setTimeout` holds. A timer that
    // fires a little early renders, finds the end ahead and waits again.
    const left = Date.parse(end) - serverNow();
    const timer = window.setTimeout(
      () => setTick((n) => n + 1),
      every === null ? left : Math.min(left, every),
    );
    return () => window.clearTimeout(timer);
  }, [end, every, tick]);
}

/** The end of a member's timeout while it lasts, else `null`; renders
 * again when it ends. */
export function useActiveTimeout(
  until: string | null | undefined,
): string | null {
  const end = running(until, serverNow());
  useRenderAt(end);
  return end;
}

/** What the hold says in place of the composer and of joining voice:
 * "Du hast eine Auszeit bis 18:30 Uhr.", "Akzeptiere die Regeln, um
 * mitzumachen." or "Du kannst in 4 Minuten schreiben." */
export function holdSentence(hold: Hold, now: number = serverNow()): string {
  switch (hold.kind) {
    case "timeout":
      return translate(servers, "timeout.own", {
        time: formatUntil(hold.until),
      });
    case "rules":
      return translate(servers, "rules.own");
    case "waiting":
      return translate(servers, "waiting.own", {
        when: timeLeft(Date.parse(hold.until) - now),
      });
  }
}

/** "in 4 Minuten", "in 30 Stunden", "in 3 Tagen": rounded up, so it never
 * names less than is left; hours up to two days. */
function timeLeft(ms: number): string {
  const minutes = Math.max(1, Math.ceil(ms / MINUTE));
  if (minutes < 60) return formatRelative(minutes, "minute");
  const hours = Math.ceil(minutes / 60);
  if (hours < 48) return formatRelative(hours, "hour");
  return formatRelative(Math.ceil(hours / 24), "day");
}
