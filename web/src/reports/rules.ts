// Client-side mirror of the operator's report checks
// (`backend/api/src/operator/reports.rs`).

import type { FieldCode } from "../api/client.ts";
import { can } from "../servers/permissions.ts";
import type { Server } from "../servers/types.ts";
import type { ReportReason } from "./types.ts";

/** The longest details of a report (operator's `reports::DETAILS_MAX`). */
export const REPORT_DETAILS_MAX = 1000;

export const REPORT_REASONS: readonly ReportReason[] = [
  "spam",
  "harassment",
  "sexual",
  "illegal",
  "other",
];

/** A report's details: required for "other"; line breaks are allowed. */
export function validateReportDetails(
  raw: string,
  reason: ReportReason,
): FieldCode | null {
  const value = raw.trim();
  if (Array.from(value).length > REPORT_DETAILS_MAX) return "too_long";
  // Operator's check: control characters other than line breaks and tabs.
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/.test(value))
    return "invalid";
  if (value.length === 0 && reason === "other") return "required";
  return null;
}

/** Who sees a server's flags and marks them done (GEL-136): the owner,
 * `moderate_members` or `manage_messages` (`administrator` holds both). */
export function isFlagModerator(
  server: Pick<Server, "role" | "permissions"> | undefined,
): boolean {
  return can(server, "moderate_members") || can(server, "manage_messages");
}
