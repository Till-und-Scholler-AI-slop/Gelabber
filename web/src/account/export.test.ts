import { QueryClient } from "@tanstack/react-query";
import { afterEach, describe, expect, it } from "vitest";

import { ApiError } from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  EVERYTHING,
  EXPORT_POLL_MS,
  exportKey,
  exportQueryOptions,
  exportRequestError,
  exportRequestFailed,
  exportRow,
  isBuilding,
  type ExportStatus,
  type ExportView,
} from "./export.ts";

const view = (state: ExportView["state"], extra: Partial<ExportView> = {}) =>
  ({
    state,
    requested_at: "2026-11-10T18:00:00Z",
    finished_at: null,
    expires_at: null,
    size_bytes: null,
    options: EVERYTHING,
    failure: null,
    can_request_at: null,
    ...extra,
  }) satisfies Required<ExportView>;

const status = (
  shown: ExportView | null,
  { mail = true, max_bytes = 10 * 1024 ** 3 } = {},
): ExportStatus => ({ export: shown, mail, max_bytes });

const READY = view("ready", {
  finished_at: "2026-11-10T18:05:00Z",
  expires_at: "2026-11-17T12:00:00Z",
  size_bytes: 2_621_440,
  // Local time, so the test reads the same in every zone.
  can_request_at: new Date(2026, 10, 11, 18, 0).toISOString(),
});
const NEXT = Date.parse(READY.can_request_at ?? "");

afterEach(() => setLocale("de", { persist: false }));

describe("the export row", () => {
  it("offers a first export, announced by mail or on this page", () => {
    expect(exportRow(status(null), NEXT)).toEqual({
      hint: "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du bekommst eine E-Mail, sobald es bereitsteht.",
      ask: "request",
      download: false,
    });
    expect(exportRow(status(null, { mail: false }), NEXT).hint).toBe(
      "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du kannst es hier herunterladen, sobald es bereitsteht.",
    );
  });

  it("waits while the archive is being built", () => {
    for (const state of ["pending", "running"] as const) {
      expect(exportRow(status(view(state)), NEXT)).toEqual({
        hint: "Wird erstellt. Das kann eine Weile dauern. Du bekommst eine E-Mail, sobald es bereitsteht.",
        ask: "building",
        download: false,
      });
      expect(exportRow(status(view(state), { mail: false }), NEXT).hint).toBe(
        "Wird erstellt. Das kann eine Weile dauern.",
      );
    }
  });

  it("offers only the download at first and says when a new one can be asked for", () => {
    expect(exportRow(status(READY), NEXT - 1)).toEqual({
      hint: "Bereit bis 17. November 2026, 2,5 MB. Einen neuen Export kannst du ab 11. November 2026, 18:00 Uhr anfordern.",
      ask: null,
      download: true,
    });
    setLocale("en", { persist: false });
    expect(exportRow(status(READY), NEXT - 1).hint).toBe(
      "Ready until 17 November 2026, 2.5 MB. You can request a new export from 11 November 2026, 18:00.",
    );
  });

  it("offers the download and a new export once a day has passed", () => {
    expect(exportRow(status(READY), NEXT)).toEqual({
      hint: "Bereit bis 17. November 2026, 2,5 MB.",
      ask: "new",
      download: true,
    });
  });

  it("says why an export failed and offers to ask again", () => {
    const failed = (extra: Partial<ExportView>) =>
      exportRow(status(view("failed", extra)), NEXT);
    expect(failed({ failure: "too_large" })).toEqual({
      hint: "Das Archiv wäre größer als 10 GB. Lass deine Dateien weg und versuche es erneut.",
      ask: "retry",
      download: false,
    });
    // Its files were left out already: that is no way out.
    expect(
      failed({
        failure: "too_large",
        options: { ...EVERYTHING, files: false },
      }).hint,
    ).toBe(
      "Das Archiv wäre größer als 10 GB. Wähle weniger aus und versuche es erneut.",
    );
    for (const failure of ["internal", null] as const)
      expect(failed({ failure }).hint).toBe(
        "Etwas ist schiefgelaufen. Versuche es erneut.",
      );
    setLocale("en", { persist: false });
    expect(failed({ failure: "too_large" }).hint).toBe(
      "The archive would be larger than 10 GB. Leave out your files and try again.",
    );
    expect(failed({ failure: "internal" }).hint).toBe(
      "Something went wrong. Try again.",
    );
  });

  it("says when a refused request can be made again", () => {
    const tooSoon = (seconds: number) =>
      exportRequestError(
        new ApiError("rate_limited", 429, "Too many.", {}, seconds),
      );
    expect(tooSoon(5 * 3600 - 30)).toBe(
      "Einen neuen Export kannst du in 5 Stunden anfordern.",
    );
    expect(tooSoon(90)).toBe(
      "Einen neuen Export kannst du in 2 Minuten anfordern.",
    );
    expect(
      exportRequestError(new ApiError("export_pending", 409, "Pending.")),
    ).toBe("Dein Export wird schon erstellt.");
    expect(
      exportRequestError(new DOMException("aborted", "AbortError")),
    ).toBeNull();
    setLocale("en", { persist: false });
    expect(tooSoon(3600)).toBe("You can request a new export in 1 hour.");
  });

  it("reads the row again when the refusal says it is out of date", () => {
    const refused = (error: unknown) => {
      const client = new QueryClient();
      client.setQueryData(exportKey("u1"), status(null));
      const message = exportRequestFailed(error, client, "u1");
      return {
        message,
        refetched: client.getQueryState(exportKey("u1"))?.isInvalidated,
      };
    };
    // Another tab or device asked already: its export is being built.
    expect(refused(new ApiError("export_pending", 409, "Pending."))).toEqual({
      message: "Dein Export wird schon erstellt.",
      refetched: true,
    });
    // A ready archive younger than a day: the row offers its download.
    expect(
      refused(new ApiError("rate_limited", 429, "Too many.", {}, 7200)),
    ).toEqual({
      message: "Einen neuen Export kannst du in 2 Stunden anfordern.",
      refetched: true,
    });
    expect(refused(new ApiError("internal", 500, "Oops."))).toMatchObject({
      refetched: false,
    });
  });
});

describe("polling the export", () => {
  it("is building only while pending or running", () => {
    expect(isBuilding(undefined)).toBe(false);
    expect(isBuilding(status(null))).toBe(false);
    expect(isBuilding(status(view("pending")))).toBe(true);
    expect(isBuilding(status(view("running")))).toBe(true);
    expect(isBuilding(status(READY))).toBe(false);
    expect(isBuilding(status(view("failed")))).toBe(false);
  });

  it("asks every 10 s while it is built, only while the page is visible", () => {
    const options = exportQueryOptions("u1");
    expect(options.queryKey).toEqual(exportKey("u1"));
    // TanStack pauses an interval in a hidden tab unless this is set.
    expect(options).not.toHaveProperty("refetchIntervalInBackground");
    const interval = options.refetchInterval as (query: {
      state: { data: ExportStatus | undefined };
    }) => number | false;
    const every = (data: ExportStatus | undefined) =>
      interval({ state: { data } });
    expect(every(undefined)).toBe(false);
    expect(every(status(null))).toBe(false);
    expect(every(status(view("pending")))).toBe(EXPORT_POLL_MS);
    expect(every(status(view("running")))).toBe(EXPORT_POLL_MS);
    expect(every(status(READY))).toBe(false);
    expect(every(status(view("failed")))).toBe(false);
    expect(EXPORT_POLL_MS).toBe(10_000);
  });
});
