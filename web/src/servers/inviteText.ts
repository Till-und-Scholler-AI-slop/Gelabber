// How an invite reads in a list: its use count and when it runs out, in
// words instead of a raw URL and a timestamp.

import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatRelative } from "../i18n/format.ts";
import type { Invite } from "./types.ts";

/** "läuft in 6 Tagen ab" */
const runsOut = (value: number, unit: Intl.RelativeTimeFormatUnit) =>
  translate(servers, "expiry.in", { when: formatRelative(value, unit) });

/** "Noch nicht benutzt", "4-mal benutzt", "1 von 5 benutzt". */
export function inviteUses({
  uses,
  max_uses: max,
}: Pick<Invite, "uses" | "max_uses">): string {
  if (max !== null) return translate(servers, "expiry.usesOf", { uses, max });
  return uses === 0
    ? translate(servers, "expiry.unused")
    : translate(servers, "expiry.uses", { count: uses });
}

/** "läuft in 6 Tagen ab", "läuft nie ab", "abgelaufen". */
export function inviteExpiry(expiresAt: string | null, now: number): string {
  if (expiresAt === null) return translate(servers, "expiry.never");
  const left = new Date(expiresAt).getTime() - now;
  if (Number.isNaN(left)) return translate(servers, "expiry.never");
  if (left <= 0) return translate(servers, "expiry.expired");
  const minutes = Math.ceil(left / 60_000);
  if (minutes < 60) return runsOut(minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (hours < 48) return runsOut(hours, "hour");
  return runsOut(Math.round(hours / 24), "day");
}

/** "4-mal benutzt, läuft in 6 Tagen ab" */
export function inviteLine(
  invite: Pick<Invite, "uses" | "max_uses" | "expires_at">,
  now: number,
): string {
  return `${inviteUses(invite)}, ${inviteExpiry(invite.expires_at, now)}`;
}
