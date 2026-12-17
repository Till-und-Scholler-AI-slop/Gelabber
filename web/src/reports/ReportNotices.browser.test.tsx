import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { useSession } from "../auth/store.ts";
import { ReportNotices } from "./ReportNotices.tsx";
import type { ReportNotice } from "./types.ts";

const notices: ReportNotice[] = [
  {
    id: "n2",
    target_kind: "message",
    target_name: "Bea",
    created_at: "2026-12-16T12:00:00Z",
  },
  {
    id: "n1",
    target_kind: "server",
    target_name: "Filmclub",
    created_at: "2026-12-15T12:00:00Z",
  },
];

beforeEach(() => {
  sent.api.mockReset();
  sent.api.mockImplementation(async (path: string) =>
    path === "/report-notices" ? notices : null,
  );
  useSession.setState({
    status: "authenticated",
    user: {
      id: "ada",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

describe("Hinweise on the overview (GEL-136)", () => {
  it("says which reports were handled until each is dismissed", async () => {
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <ReportNotices />
      </QueryClientProvider>,
    );
    const block = page.getByRole("region", { name: "Hinweise" });
    await expect
      .element(
        block.getByText(
          "Deine Meldung zur Nachricht von Bea wurde bearbeitet.",
        ),
      )
      .toBeVisible();
    await expect
      .element(block.getByText("Deine Meldung zu Filmclub wurde bearbeitet."))
      .toBeVisible();
    await userEvent.click(
      block.getByRole("button", { name: "Ausblenden" }).first(),
    );
    await expect
      .element(
        page.getByText("Deine Meldung zur Nachricht von Bea", { exact: false }),
      )
      .not.toBeInTheDocument();
    expect(sent.api).toHaveBeenCalledWith("/report-notices/n2", {
      method: "DELETE",
    });
    await userEvent.click(block.getByRole("button", { name: "Ausblenden" }));
    await expect.element(block).not.toBeInTheDocument();
  });
});
