import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";

const mocks = vi.hoisted(() => ({ notify: vi.fn() }));
vi.mock("../components/toasts.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../components/toasts.ts")>()),
  notify: mocks.notify,
}));

import { applyReportFrame, reportKeys } from "./queries.ts";
import type { FlagPage, ReportNotice } from "./types.ts";

const stamp = { userId: "lena", generation: 1 };

function client() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } },
  });
}

const notice = (id: string, name = "Filmclub"): ReportNotice => ({
  id,
  target_kind: "server",
  target_name: name,
  created_at: "2026-12-16T12:00:00Z",
});

beforeEach(() => mocks.notify.mockClear());
afterEach(() => setLocale("de", { persist: false }));

describe("fl: a server's open flags changed", () => {
  it("sets that server's count and marks only its list stale", () => {
    const queryClient = client();
    const flags = reportKeys.flags(stamp.userId, stamp.generation, "home");
    const other = reportKeys.flags(stamp.userId, stamp.generation, "other");
    const empty: FlagPage = { total: 0, flags: [] };
    queryClient.setQueryData(flags, empty);
    queryClient.setQueryData(other, empty);
    applyReportFrame(queryClient, stamp, { op: "fl", s: "home", n: 2 });
    expect(
      queryClient.getQueryData(
        reportKeys.flagCount(stamp.userId, stamp.generation, "home"),
      ),
    ).toBe(2);
    expect(queryClient.getQueryState(flags)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(other)?.isInvalidated).toBe(false);
    expect(mocks.notify).not.toHaveBeenCalled();
  });
});

describe("rh: a report was handled", () => {
  it("adds the notice on top and says it", () => {
    const queryClient = client();
    const key = reportKeys.notices(stamp.userId, stamp.generation);
    queryClient.setQueryData(key, [notice("old")]);
    applyReportFrame(queryClient, stamp, { op: "rh", n: notice("new") });
    expect(
      queryClient.getQueryData<ReportNotice[]>(key)?.map((n) => n.id),
    ).toEqual(["new", "old"]);
    expect(mocks.notify).toHaveBeenCalledWith(
      "Deine Meldung zu Filmclub wurde bearbeitet.",
    );
  });

  it("names a message by its author, in English too", () => {
    setLocale("en", { persist: false });
    applyReportFrame(client(), stamp, {
      op: "rh",
      n: { ...notice("n1", "Bea"), target_kind: "message" },
    });
    expect(mocks.notify).toHaveBeenCalledWith(
      "Your report about the message from Bea was handled.",
    );
  });

  it("says a notice once, and nothing it cannot read", () => {
    const queryClient = client();
    const key = reportKeys.notices(stamp.userId, stamp.generation);
    queryClient.setQueryData(key, [notice("n1")]);
    applyReportFrame(queryClient, stamp, { op: "rh", n: notice("n1") });
    applyReportFrame(queryClient, stamp, {
      op: "rh",
      n: { ...notice("n2"), target_kind: "channel" },
    });
    applyReportFrame(queryClient, stamp, { op: "rh", n: null });
    expect(queryClient.getQueryData<ReportNotice[]>(key)).toHaveLength(1);
    expect(mocks.notify).not.toHaveBeenCalled();
  });

  it("leaves the other account frames alone", () => {
    const queryClient = client();
    applyReportFrame(queryClient, stamp, { op: "jq", s: "home", n: 1 });
    expect(queryClient.getQueryCache().getAll()).toHaveLength(0);
    expect(mocks.notify).not.toHaveBeenCalled();
  });
});
