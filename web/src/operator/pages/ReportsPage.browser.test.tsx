import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { OperatorOverview, ReportPage, ServerReport } from "../types.ts";

const fixture = vi.hoisted(() => ({
  navigate: vi.fn(),
  reports: { reports: [], total: 0 } as ReportPage,
  overview: undefined as OperatorOverview | undefined,
  updatePreferences: vi.fn(async (input: { report_mail: boolean }) => input),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../../auth/store.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "lena" }, operator: true }),
}));
vi.mock("../../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../auth/scope.ts")>()),
  useUserId: () => "lena",
}));
// The list and the overview as the server has them.
vi.mock("../queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../queries.ts")>()),
  useOperatorReports: () => ({ data: fixture.reports }),
  useOperatorOverview: () => ({ data: fixture.overview }),
}));
vi.mock("../api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api.ts")>()),
  updatePreferences: fixture.updatePreferences,
}));

import { ReportsPage } from "./ReportsPage.tsx";

const report: ServerReport = {
  id: "r1",
  kind: "server",
  target_id: "s1",
  server: {
    id: "s1",
    name: "Filmclub",
    icon_url: null,
    blocked: false,
    directory: "off",
    member: false,
  },
  reporter: { id: "tom", name: "Tom" },
  reason: "spam",
  details: "",
  status: "open",
  created_at: new Date().toISOString(),
  resolved_at: null,
  resolved_by: null,
  resolution_note: null,
  snapshot: null,
};
const overview: OperatorOverview = {
  registration: "open",
  mail: true,
  mail_failing: false,
  open_reports: 1,
  open_feedback: 0,
  report_mail: true,
  profile_badge: false,
  warnings: [],
};

beforeEach(() => {
  fixture.reports = { reports: [report], total: 1 };
  fixture.overview = overview;
});
afterEach(() => vi.clearAllMocks());

const show = (server?: string) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ReportsPage server={server} />
    </QueryClientProvider>,
  );

describe("Meldungen of one server", () => {
  it("goes back to every report when the filter is removed", async () => {
    await show("s1");
    await expect.element(page.getByText("Server: Filmclub")).toBeVisible();
    await userEvent.click(
      page.getByRole("button", {
        name: "Filter „Server: Filmclub“ entfernen",
      }),
    );
    expect(fixture.navigate).toHaveBeenCalledWith({
      to: "/operator/$page",
      params: { page: "reports" },
    });
  });
});

describe("the report mail", () => {
  it("is turned off for this operator with one click", async () => {
    await show();
    const mail = page.getByRole("switch", {
      name: /Mich per E-Mail über neue Meldungen informieren/,
    });
    await expect.element(mail).toBeChecked();
    await userEvent.click(mail);
    await vi.waitFor(() =>
      expect(fixture.updatePreferences).toHaveBeenCalledWith(
        { report_mail: false },
        expect.anything(),
      ),
    );
  });
});
