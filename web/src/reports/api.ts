import { api } from "../api/client.ts";
import type { ReportInput, ReportTarget } from "./types.ts";

const COLLECTION = {
  server: "servers",
  message: "messages",
  account: "users",
} as const satisfies Record<ReportTarget["kind"], string>;

/**
 * Files a report with the operator: `201` for a new one, `200` with the
 * caller's report that is still open on the same target.
 */
export const fileReport = (target: ReportTarget, input: ReportInput) =>
  api<{ id: string; created_at: string }>(
    `/${COLLECTION[target.kind]}/${target.id}/reports`,
    { method: "POST", body: input },
  );
