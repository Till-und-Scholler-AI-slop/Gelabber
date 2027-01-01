import { api } from "../api/client.ts";
import type {
  FlagPage,
  ReportInput,
  ReportNotice,
  ReportTarget,
  ReportTo,
} from "./types.ts";

/** Where each kind is filed: reports go to the operator, a flag to the
 * server's moderators. */
const ROUTE = {
  server: (id) => `/servers/${id}/reports`,
  operator: (id) => `/messages/${id}/reports`,
  account: (id) => `/users/${id}/reports`,
  moderators: (id) => `/messages/${id}/flags`,
} as const satisfies Record<
  Exclude<ReportTarget["kind"], "message"> | ReportTo,
  (id: string) => string
>;

/**
 * Files a report or a flag: `201` for a new one, `200` with the caller's
 * one that is still open on the same target.
 */
export const fileReport = (
  target: ReportTarget,
  input: ReportInput,
  /** Whom a message goes to. */
  to: ReportTo = "operator",
) =>
  api<{ id: string; created_at: string }>(
    ROUTE[target.kind === "message" ? to : target.kind](target.id),
    {
      method: "POST",
      body:
        target.kind === "account" && target.server
          ? { ...input, server_id: target.server }
          : input,
    },
  );

/** A server's open flags, oldest first; flag moderators only. */
export const listFlags = (serverId: string, signal?: AbortSignal) =>
  api<FlagPage>(`/servers/${serverId}/flags`, { signal });

/** Marks a flag done; again is fine. */
export const markFlagDone = (id: string) =>
  api<null>(`/flags/${id}/done`, { method: "POST" });

/** The caller's "handled" notices, newest first. */
export const listReportNotices = (signal?: AbortSignal) =>
  api<ReportNotice[]>("/report-notices", { signal });

export const dismissReportNotice = (id: string) =>
  api<null>(`/report-notices/${id}`, { method: "DELETE" });
