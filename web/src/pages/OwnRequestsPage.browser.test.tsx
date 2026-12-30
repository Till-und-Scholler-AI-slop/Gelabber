// GEL-150: "Deine Anfragen" lists what waits and what was declined, and
// withdraws; the dialog to ask shows the server's question and its rule.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import type { Listing, OwnJoinRequest } from "../discover/types.ts";

const remote = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: remote.api,
}));

import { ApiError } from "../api/client.ts";
import { RequestJoinDialog } from "../components/DirectoryDialogs.tsx";
import { OwnRequestsPage } from "./OwnRequestsPage.tsx";

let own: OwnJoinRequest[];
const calls = (method: string) =>
  remote.api.mock.calls
    .filter(([, options]) => options?.method === method)
    .map(([path, options]) => [path, options.body]);

beforeEach(() => {
  own = [
    {
      server_id: "garten",
      name: "Garten",
      icon_url: null,
      state: "pending",
      created_at: "2026-12-20T10:00:00Z",
      retry_at: null,
    },
    {
      server_id: "film",
      name: "Filmclub",
      icon_url: null,
      state: "declined",
      created_at: "2026-12-18T10:00:00Z",
      retry_at: "2026-12-29T10:00:00Z",
    },
  ];
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.com" } as never,
  });
  remote.api.mockImplementation(async () => own);
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  remote.api.mockReset();
});

const show = (content: ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      {content}
    </QueryClientProvider>,
  );

it("lists the requests with their date and state, and withdraws one", async () => {
  await show(<OwnRequestsPage />);
  const rows = page.getByRole("listitem");
  await expect.element(rows.nth(0)).toMatchTextContent("Garten");
  await expect
    .element(rows.nth(0))
    .toMatchTextContent("Angefragt am 20. Dezember 2026");
  await expect
    .element(rows.nth(1))
    .toMatchTextContent(
      "Nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen.",
    );
  // Only what waits can be withdrawn.
  const withdraw = page.getByRole("button", { name: "Zurückziehen" });
  expect(withdraw.elements()).toHaveLength(1);
  await userEvent.click(withdraw);
  await expect.element(page.getByText("Garten")).not.toBeInTheDocument();
  expect(calls("DELETE")).toEqual([
    ["/users/me/join-requests/garten", undefined],
  ]);
  await expect.element(page.getByText("Filmclub")).toBeVisible();
});

it("says when there are none", async () => {
  own = [];
  await show(<OwnRequestsPage />);
  await expect
    .element(page.getByText("Du hast keine Beitrittsanfragen."))
    .toBeVisible();
});

const listing: Listing = {
  server_id: "garten",
  name: "Garten",
  icon_url: null,
  description: "Beete.",
  language: "de",
  topic: "gaming",
  member_count: 3,
  join_mode: "request",
  request_prompt: "Was baust du an?",
  message_required: true,
  member: false,
  request: null,
  retry_at: null,
};

it("asks the server's question and wants an answer", async () => {
  await show(<RequestJoinDialog listing={listing} onClose={() => {}} />);
  const field = page.getByRole("textbox", { name: "Was baust du an?" });
  const submit = page.getByRole("button", { name: "Anfrage senden" });
  await expect.element(submit).toHaveAttribute("aria-disabled", "true");
  await userEvent.type(field, "{Enter}");
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  expect(calls("POST")).toEqual([]);
  await userEvent.fill(field, "Tomaten");
  await userEvent.click(submit);
  await expect
    .poll(() => calls("POST"))
    .toEqual([["/directory/listings/garten/request", { message: "Tomaten" }]]);
});

it("says that an answer is optional, until the server wants one after all", async () => {
  await show(
    <RequestJoinDialog
      listing={{ ...listing, message_required: false }}
      onClose={() => {}}
    />,
  );
  const field = page.getByRole("textbox", { name: "Was baust du an?" });
  await expect.element(field).toHaveAccessibleDescription(/Optional/);
  remote.api.mockRejectedValue(
    new ApiError("validation_failed", 422, "invalid", { message: "required" }),
  );
  await userEvent.click(page.getByRole("button", { name: "Anfrage senden" }));
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
});
