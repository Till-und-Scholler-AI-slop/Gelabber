// What someone pastes into "Einladungslink oder Code": a full link, a link
// without "https://", a bare `/invite/<code>` path or just the code. A
// template link (GEL-142) goes in the same field, but not its bare code,
// which looks like an invite's.

import { ApiError } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { daysBetween, formatRelative } from "../i18n/format.ts";

/** Same shape as the API's codes: 12 characters, nothing confusable. */
const CODE = /^[abcdefghjkmnpqrstuvwxyz23456789]{12}$/;

/** An invite or a template of another instance, to open in the browser. */
export type ForeignInvite = {
  /** To show, as the browser resolves it: punycode for letters outside
   * ASCII, so a look-alike name shows. A long one loses its start, as its
   * end says whose it is. */
  host: string;
  /** Only scheme, host and code of what was entered. */
  url: string;
};

export type InviteInputError =
  | { error: "empty" | "invalid" }
  /** `invite` only for `http(s)://<host>/invite/<code>` and
   * `…/template/<code>`. */
  | { error: "foreign"; invite: ForeignInvite | null };

type Linked = { code: string } | { template: string };

export type ParsedInvite = Linked | InviteInputError;

const HOST_SHOWN = 32;

function fromPath(path: string): Linked | { error: "invalid" } {
  const match = /^\/(invite|template)\/([^/?#]+)\/?$/.exec(path);
  if (!match) return { error: "invalid" };
  const parsed = bareCode(match[2]);
  return match[1] === "template" && "code" in parsed
    ? { template: parsed.code }
    : parsed;
}

function bareCode(value: string): { code: string } | { error: "invalid" } {
  const code = value.toLowerCase();
  return CODE.test(code) ? { code } : { error: "invalid" };
}

/** `origin` is this app's own, e.g. `window.location.origin`. */
export function parseInvite(input: string, origin: string): ParsedInvite {
  const value = input.trim();
  if (!value) return { error: "empty" };
  const own = new URL(origin);
  if (value.startsWith("/")) return fromPath(value);
  const withScheme = /^https?:\/\//i.test(value);
  let url: URL | null = null;
  try {
    if (withScheme) url = new URL(value);
    else if (/^[^\s/]+\.[^\s/]+\/(?:invite|template)\//i.test(value))
      url = new URL(`${own.protocol}//${value}`);
  } catch {
    return { error: "invalid" };
  }
  if (url) {
    const linked = fromPath(url.pathname);
    if (url.host === own.host) return linked;
    const path =
      "error" in linked ? null : url.pathname.toLowerCase().replace(/\/$/, "");
    return {
      error: "foreign",
      invite:
        withScheme && path
          ? {
              host:
                url.host.length > HOST_SHOWN
                  ? `…${url.host.slice(1 - HOST_SHOWN)}`
                  : url.host,
              url: `${url.protocol}//${url.host}${path}`,
            }
          : null,
    };
  }
  return bareCode(value);
}

/** Opens an invite of another instance in a new tab. */
export function openForeignInvite(invite: ForeignInvite) {
  window.open(invite.url, "_blank", "noopener,noreferrer");
}

export function inviteInputMessage({ error }: InviteInputError): string {
  switch (error) {
    case "empty":
      return translate(servers, "join.error.empty");
    case "foreign":
      return translate(servers, "join.error.foreign");
    case "invalid":
      return translate(servers, "join.error.invalid");
  }
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["day", 86_400_000],
  ["hour", 3_600_000],
  ["minute", 60_000],
];

/** "läuft in 6 Tagen ab", "läuft morgen ab"; `null` for a link without end. */
export function inviteExpiry(
  expiresAt: string | null,
  now = Date.now(),
): string | null {
  if (!expiresAt) return null;
  const left = Date.parse(expiresAt) - now;
  if (Number.isNaN(left)) return null;
  if (left <= 0) return translate(servers, "expiry.expired");
  const [unit, size] =
    UNITS.find(([, ms]) => left >= ms) ?? UNITS[UNITS.length - 1];
  const count =
    unit === "day" ? daysBetween(now, now + left) : Math.round(left / size);
  return translate(servers, "expiry.in", {
    when: formatRelative(Math.max(1, count), unit, { numeric: "auto" }),
  });
}

/** The reason a moderator gave for the ban behind a `403 banned`, which
 * only the banned account itself receives (GEL-118); null without one. */
export function bannedReason(error: unknown): string | null {
  if (!(error instanceof ApiError) || error.code !== "banned") return null;
  const reason = error.body.reason;
  return typeof reason === "string" && reason.trim() !== "" ? reason : null;
}
