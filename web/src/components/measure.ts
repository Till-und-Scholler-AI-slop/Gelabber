// An operator measure as the person it hits reads it (GEL-176): a blocked
// server, a delisted server, a disabled account. The API sends it as
// `{ reason, until, contact }`; the sign-in refusal spreads the same fields
// over its error body.

import { ApiError } from "../api/client.ts";

export type Measure = {
  /** `null` for a measure from before v0.20. */
  reason: string | null;
  /** RFC 3339; `null` without an end date. */
  until: string | null;
  /** The instance's `API_OPERATOR_CONTACT`: `mailto:…` or `https://…`;
   * `null` when unset, and the imprint stands in. */
  contact: string | null;
};

/** Where "Wende dich an den Betreiber" leads, and what the link says. */
export type ContactLink = { href: string; label: string; mail: boolean };

/** A `mailto:` shows its address, an `https://` URL itself; anything else
 * is no link this page follows, so the imprint stands in. */
export function contactLink(contact: string | null): ContactLink | null {
  if (!contact) return null;
  if (contact.startsWith("mailto:")) {
    const address = contact.slice("mailto:".length).split("?")[0];
    let label = address;
    try {
      label = decodeURIComponent(address);
    } catch {
      /* Shown as configured. */
    }
    return label ? { href: contact, label, mail: true } : null;
  }
  if (contact.startsWith("https://"))
    return { href: contact, label: contact, mail: false };
  return null;
}

const text = (value: unknown): string | null =>
  typeof value === "string" && value.trim() !== "" ? value : null;

/** The measure behind a `403 account_disabled`; `null` for any other
 * error. A field the body leaves out is `null`. */
export function disabledMeasure(error: unknown): Measure | null {
  if (!(error instanceof ApiError) || error.code !== "account_disabled")
    return null;
  const until = text(error.body.until);
  return {
    reason: text(error.body.reason),
    until: until !== null && !Number.isNaN(Date.parse(until)) ? until : null,
    contact: text(error.body.contact),
  };
}
