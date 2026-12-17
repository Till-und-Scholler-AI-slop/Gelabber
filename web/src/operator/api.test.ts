import { describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({ body: undefined as unknown }));

vi.mock("../api/client.ts", () => ({
  api: vi.fn(async () => fixture.body),
}));

import { api } from "../api/client.ts";
import { listReports, updatePreferences } from "./api.ts";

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
