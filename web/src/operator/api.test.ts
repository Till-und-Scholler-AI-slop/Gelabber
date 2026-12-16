import { beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({ body: undefined as unknown }));

vi.mock("../api/client.ts", () => ({
  api: vi.fn(async () => fixture.body),
}));

import { listReports, resolveReport } from "./api.ts";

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
