import { beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({ body: undefined as unknown }));

vi.mock("../api/client.ts", () => ({
  api: vi.fn(async () => fixture.body),
}));

import { api } from "../api/client.ts";
import {
  getFeedback,
  getOverview,
  listFeedback,
  listReports,
  resolveReport,
  updatePreferences,
} from "./api.ts";

// A report as a v0.19 server sends it: no `kind`, no `target_id`.
const v019Report = {
  id: "r1",
  server: {
    id: "s1",
    name: "Filmclub",
    icon_url: null,
    blocked: false,
    directory: "off",
  },
  reporter: { id: "tom", name: "Tom" },
  reason: "spam",
  details: "",
  status: "open",
  created_at: "2026-12-01T10:00:00Z",
  resolved_at: null,
  resolved_by: null,
  resolution_note: null,
  snapshot: null,
};

describe("reports of a v0.19 server", () => {
  beforeEach(() => {
    fixture.body = undefined;
  });

  it("are listed as server reports", async () => {
    fixture.body = { reports: [v019Report], total: 1 };
    const page = await listReports({ status: "open" });
    expect(page.total).toBe(1);
    expect(page.reports[0]).toMatchObject({
      id: "r1",
      kind: "server",
      target_id: "s1",
    });
  });

  it("come back from resolving as server reports", async () => {
    fixture.body = { ...v019Report, status: "dismissed" };
    expect(await resolveReport("r1", { status: "dismissed" })).toMatchObject({
      kind: "server",
      target_id: "s1",
      status: "dismissed",
    });
  });

  it("leave a report that names its kind as it is", async () => {
    const message = {
      ...v019Report,
      kind: "message",
      target_id: "m1",
      server: null,
    };
    fixture.body = { reports: [message], total: 1 };
    expect((await listReports({ status: "open" })).reports[0]).toEqual(message);
  });
});

describe("what a server before GEL-172 leaves out", () => {
  beforeEach(() => {
    fixture.body = undefined;
    vi.mocked(api).mockClear();
  });

  it("an overview without warnings and report mail has none", async () => {
    fixture.body = {
      registration: "open",
      mail: true,
      mail_failing: false,
      open_reports: 1,
      open_feedback: 0,
    };
    expect(await getOverview()).toMatchObject({
      report_mail: null,
      warnings: [],
    });
    const warnings = [{ text: "MinIO als root", docs: "deploy/README.md#x" }];
    fixture.body = {
      ...(fixture.body as object),
      report_mail: false,
      warnings,
    };
    expect(await getOverview()).toMatchObject({ report_mail: false, warnings });
  });

  it("a reported server without member is not the operator's", async () => {
    fixture.body = { reports: [v019Report], total: 1 };
    const [report] = (await listReports({ status: "open" })).reports;
    expect(report?.server?.member).toBe(false);
    fixture.body = {
      reports: [
        {
          ...v019Report,
          kind: "server",
          target_id: "s1",
          server: { ...v019Report.server, member: true },
        },
      ],
      total: 1,
    };
    const [member] = (await listReports({ status: "open" })).reports;
    expect(member?.server?.member).toBe(true);
  });

  it("a feedback entry without place has none", async () => {
    const entry = { id: "f1", context: { page: "/s/s1" } };
    fixture.body = entry;
    expect((await getFeedback("f1")).place).toBeNull();
    fixture.body = { entries: [entry], total: 1 };
    expect((await listFeedback({})).entries[0]?.place).toBeNull();
  });
});

describe("reports of one server", () => {
  it("ask the API for that server only", async () => {
    fixture.body = { reports: [], total: 0 };
    await listReports({ status: "closed", server: "s1" });
    expect(vi.mocked(api).mock.calls.at(-1)?.[0]).toBe(
      "/operator/reports?status=closed&server=s1",
    );
  });
});

describe("the report mail", () => {
  it("is switched for this operator through its route", async () => {
    fixture.body = { report_mail: false };
    expect(await updatePreferences({ report_mail: false })).toEqual({
      report_mail: false,
    });
    expect(vi.mocked(api)).toHaveBeenLastCalledWith("/operator/preferences", {
      method: "PATCH",
      body: { report_mail: false },
    });
  });
});
