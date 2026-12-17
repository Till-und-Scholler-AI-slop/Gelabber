import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-331: the dialog that asks what the archive contains, and the new
// export an open page offers once the day is over.

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { ApiError } from "../api/client.ts";
import { EVERYTHING, type ExportStatus, type ExportView } from "./export.ts";
import { ExportRow } from "./ExportRow.tsx";

const status = (shown: Partial<ExportView> | null): ExportStatus => ({
  export: shown && {
    state: "ready",
    requested_at: "2026-11-10T18:00:00Z",
    finished_at: null,
    expires_at: "2036-11-17T12:00:00Z",
    size_bytes: 2_621_440,
    options: EVERYTHING,
    failure: null,
    can_request_at: null,
    ...shown,
  },
  mail: true,
  max_bytes: 10 * 1024 ** 3,
});

/** The row over an API that shows `current` and answers a request with
 * `answer`. */
async function row(current: ExportStatus, answer?: () => ExportStatus) {
  server.api.mockImplementation(
    (_path: string, options?: { method?: string }) => {
      if (options?.method !== "POST") return Promise.resolve(current);
      return new Promise((resolve) => resolve(answer?.()));
    },
  );
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <ul>
        <ExportRow userId="u1" />
      </ul>
    </QueryClientProvider>,
  );
}

const button = (name: string) => page.getByRole("button", { name });
const dialog = () => page.getByRole("dialog", { name: "Export anfordern" });
const requests = () =>
  server.api.mock.calls
    .filter(([, options]) => options?.method === "POST")
    .map(([path, options]) => [path, options.body]);

beforeEach(() => server.api.mockReset());

describe("requesting an export", () => {
  it("asks for what is ticked, everything at first, and keeps focus on the row", async () => {
    await row(status(null), () => status({ state: "pending" }));
    await userEvent.click(button("Export anfordern"));
    for (const part of [
      "Konto und Profil",
      "Nachrichten",
      "Gesendete Dateien",
      "Eigene Server",
    ])
      await expect
        .element(dialog().getByRole("checkbox", { name: part }))
        .toBeChecked();
    await userEvent.click(
      dialog().getByRole("checkbox", { name: "Gesendete Dateien" }),
    );
    await userEvent.click(
      dialog().getByRole("button", { name: "Export anfordern" }),
    );
    await expect.element(dialog()).not.toBeInTheDocument();
    expect(requests()).toEqual([
      ["/me/export", { ...EVERYTHING, files: false }],
    ]);
    await expect.element(button("Wird erstellt…")).toHaveFocus();
  });

  it("sends nothing while nothing is ticked", async () => {
    await row(status(null));
    await userEvent.click(button("Export anfordern"));
    const submit = dialog().getByRole("button", { name: "Export anfordern" });
    await expect.element(submit).toBeEnabled();
    for (const box of dialog().getByRole("checkbox").elements())
      await userEvent.click(box);
    await expect.element(submit).toBeDisabled();
    expect(requests()).toEqual([]);
  });

  it("says on the row why a request was refused", async () => {
    await row(status(null), () => {
      throw new ApiError("export_pending", 409, "Pending.");
    });
    await userEvent.click(button("Export anfordern"));
    await userEvent.click(
      dialog().getByRole("button", { name: "Export anfordern" }),
    );
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect
      .element(page.getByText("Dein Export wird schon erstellt."))
      .toBeVisible();
  });
});

describe("a ready export", () => {
  it("is joined by a new one on an open page once the day is over", async () => {
    await row(
      status({ can_request_at: new Date(Date.now() + 1500).toISOString() }),
    );
    await expect
      .element(page.getByRole("link", { name: "Herunterladen" }))
      .toBeVisible();
    await expect.element(button("Neuer Export")).not.toBeInTheDocument();
    await expect
      .element(button("Neuer Export"), { timeout: 10_000 })
      .toBeVisible();
    await userEvent.click(button("Neuer Export"));
    await expect
      .element(page.getByText("Das bisherige Archiv wird dabei gelöscht."))
      .toBeVisible();
  });
});
