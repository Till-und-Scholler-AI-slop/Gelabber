// The data export of an account (#519): `GET`/`POST /api/me/export` and
// the download, and how the row in Sicherheit → Kontodaten words its state
// (ExportRow.tsx).

import {
  queryOptions,
  useQuery,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { API_BASE, ApiError, api, serverNow } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import {
  formatDate,
  formatRelative,
  formatOClock,
  formatWholeBytes,
} from "../i18n/format.ts";
import { formatSize } from "../messages/rules.ts";

export type ExportState = "pending" | "running" | "ready" | "failed";

/** What an archive can contain, in the dialog's order (GEL-331). */
export const EXPORT_PARTS = [
  "account",
  "messages",
  "files",
  "servers",
] as const;
export type ExportPart = (typeof EXPORT_PARTS)[number];
export type ExportOptions = Record<ExportPart, boolean>;

export const EVERYTHING: ExportOptions = {
  account: true,
  messages: true,
  files: true,
  servers: true,
};

/** The account's one export, as the API shows it. */
export type ExportView = {
  state: ExportState;
  requested_at: string;
  finished_at: string | null;
  expires_at: string | null;
  size_bytes: number | null;
  options: ExportOptions;
  /** Why it failed; null also for a failure from before v0.22. */
  failure: "too_large" | "internal" | null;
  /** From when on a new one can be requested, while this one is ready. */
  can_request_at: string | null;
};

/** The export, if any, whether a mail announces it when ready, and the
 * largest archive the server builds. */
export type ExportStatus = {
  export: ExportView | null;
  mail: boolean;
  max_bytes: number;
};

/** A plain link: the archive comes as a download (`attachment`). */
export const EXPORT_DOWNLOAD_URL = `${API_BASE}/me/export/download`;

/** While an export is being built, the page asks again this often. */
export const EXPORT_POLL_MS = 10_000;

export function getExport(signal?: AbortSignal): Promise<ExportStatus> {
  return api<ExportStatus>("/me/export", signal ? { signal } : {});
}

/** Asks for a new archive of these parts (202), replacing a failed or
 * day-old one. */
export function requestExport(options: ExportOptions): Promise<ExportStatus> {
  return api<ExportStatus>("/me/export", { method: "POST", body: options });
}

export function exportKey(userId: string) {
  return ["account", "export", userId] as const;
}

export function isBuilding(status: ExportStatus | undefined): boolean {
  const state = status?.export?.state;
  return state === "pending" || state === "running";
}

/**
 * The export of "Kontodaten". While it is being built it is read again
 * every 10 s, and only while the page is visible (the query's interval
 * pauses in a background tab).
 */
export function useExport(userId: string) {
  return useQuery(exportQueryOptions(userId));
}

export function exportQueryOptions(userId: string) {
  return queryOptions({
    queryKey: exportKey(userId),
    queryFn: ({ signal }) => getExport(signal),
    refetchInterval: (query) =>
      isBuilding(query.state.data) ? EXPORT_POLL_MS : false,
  });
}

/**
 * The server's time for `exportRow`: it moves on when the next export can be
 * requested, so an open page offers it then.
 */
export function useExportClock(status: ExportStatus | undefined): number {
  const [now, setNow] = useState(serverNow);
  const at = status?.export?.can_request_at ?? null;
  useEffect(() => {
    if (at === null) return;
    const next = Date.parse(at);
    const timer = setTimeout(
      () => setNow(next),
      Math.max(0, next - serverNow()),
    );
    return () => clearTimeout(timer);
  }, [at]);
  return now;
}

export type ExportRowState = {
  hint: string;
  /** The button that asks for an export, or `building` while one is made;
   * null while the ready one is too young to be replaced. */
  ask: "request" | "retry" | "new" | "building" | null;
  download: boolean;
};

/** The row's hint and buttons for an export state at `now` (epoch ms). */
export function exportRow(status: ExportStatus, now: number): ExportRowState {
  const view = status.export;
  const mail = translate(account, "export.hint.mail");
  switch (view?.state) {
    case undefined:
      return {
        hint: `${translate(account, "export.hint.none")} ${
          status.mail ? mail : translate(account, "export.hint.noMail")
        }`,
        ask: "request",
        download: false,
      };
    case "pending":
    case "running": {
      const building = translate(account, "export.hint.building");
      return {
        hint: status.mail ? `${building} ${mail}` : building,
        ask: "building",
        download: false,
      };
    }
    case "ready": {
      const ready = translate(account, "export.hint.ready", {
        date: view.expires_at ? formatDate(view.expires_at) : "",
        size: formatSize(view.size_bytes ?? 0),
      });
      const next = view.can_request_at;
      if (next === null || Date.parse(next) <= now)
        return { hint: ready, ask: "new", download: true };
      const wait = translate(account, "export.hint.next", {
        date: formatDate(next),
        time: formatOClock(next),
      });
      return { hint: `${ready} ${wait}`, ask: null, download: true };
    }
    case "failed":
      return { hint: failureHint(status, view), ask: "retry", download: false };
  }
}

/** Why the export failed, with the way out. */
function failureHint(status: ExportStatus, view: ExportView): string {
  if (view.failure !== "too_large")
    return translate(account, "export.hint.failed");
  return translate(
    account,
    view.options.files
      ? "export.hint.tooLarge"
      : "export.hint.tooLargeWithoutFiles",
    { size: formatWholeBytes(status.max_bytes) },
  );
}

/**
 * Why a request was refused: a younger ready export (429) says when the
 * next one can be asked for; anything else is the standard error line.
 */
export function exportRequestError(error: unknown): string | null {
  if (error instanceof DOMException && error.name === "AbortError") return null;
  if (!(error instanceof ApiError)) return errorMessage("internal");
  if (error.code === "rate_limited" && error.retryAfter)
    return translate(account, "export.tooSoon", {
      when: waitWords(error.retryAfter),
    });
  return apiErrorMessage(error);
}

/**
 * A refused request means the row is out of date: another tab or device
 * asked already (409), or its archive is ready and younger than a day
 * (429). The row is read again, and the message is the row's error line.
 */
export function exportRequestFailed(
  error: unknown,
  queryClient: QueryClient,
  userId: string,
): string | null {
  if (
    error instanceof ApiError &&
    (error.code === "export_pending" || error.code === "rate_limited")
  )
    void queryClient.invalidateQueries({ queryKey: exportKey(userId) });
  return exportRequestError(error);
}

/** "in 5 Stunden", "in 12 Minuten", "in 30 Sekunden". */
function waitWords(seconds: number): string {
  if (seconds < 60) return formatRelative(Math.ceil(seconds), "second");
  if (seconds < 3600) return formatRelative(Math.ceil(seconds / 60), "minute");
  return formatRelative(Math.ceil(seconds / 3600), "hour");
}
