// A sign-in refused as `account_deactivated` (GEL-287): the account waits
// for its owner to restore it, and with `until` it is deleted then (GEL-291).

import { ApiError } from "../api/client.ts";

/** `until`: when the scheduled deletion is carried out; `null` for an
 * account that is only deactivated. */
export type Deactivation = { until: string | null };

/** The refusal's deactivation, or `null` for any other error. */
export function deactivationOf(error: unknown): Deactivation | null {
  if (!(error instanceof ApiError) || error.code !== "account_deactivated")
    return null;
  return { until: deletionDate(error.body.until) };
}

/** A deletion date the page can show, or `null`. */
export function deletionDate(value: unknown): string | null {
  return typeof value === "string" && !Number.isNaN(Date.parse(value))
    ? value
    : null;
}
