// When an event is, in the reader's time zone and time format.

import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatTime } from "../i18n/format.ts";
import { formatSendAt } from "../scheduled/times.ts";
import { OPEN_END_MS, type ServerEvent } from "./api.ts";

type Times = Pick<ServerEvent, "starts_at" | "ends_at">;

/** When it is over: at its end, or two hours after the start without one. */
export const endOf = ({ starts_at, ends_at }: Times): number =>
  ends_at ? Date.parse(ends_at) : Date.parse(starts_at) + OPEN_END_MS;

export const hasBegun = ({ starts_at }: Times, now: Date): boolean =>
  Date.parse(starts_at) <= now.getTime();

/** "Heute, 20:00", with an end "Heute, 20:00 – 22:00", and with one on
 * another day that day as well. */
export function eventTime({ starts_at, ends_at }: Times, now: Date): string {
  const start = formatSendAt(starts_at, now);
  if (!ends_at) return start;
  const sameDay =
    new Date(starts_at).toDateString() === new Date(ends_at).toDateString();
  return translate(servers, "events.fromTo", {
    start,
    end: sameDay ? formatTime(ends_at) : formatSendAt(ends_at, now),
  });
}
