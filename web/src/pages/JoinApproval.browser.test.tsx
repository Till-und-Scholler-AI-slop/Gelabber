// "Neue Mitglieder brauchen eine Freigabe" (GEL-153): the owner's setting,
// and the request someone sends through an invite link then.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const CODE = "k7xm2pqrstuv";
const remote = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: remote.api,
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  useParams: () => ({ code: CODE }),
  useNavigate: () => vi.fn(),
  useBlocker: () => {},
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));

import { useSession } from "../auth/store.ts";
import type { InviteApproval, ServerDetail } from "../servers/types.ts";
import { InvitePage } from "./InvitePage.tsx";
import { JoinApprovalForm } from "./JoinApproval.tsx";

type Call = { method?: string; body?: unknown };
const sent = () =>
  remote.api.mock.calls
    .filter(([, options]) => (options as Call | undefined)?.method)
    .map(([path, { method, body }]) => [method, path, body]);

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.com" } as never,
  });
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

it("requests to join through the link, and withdraws", async () => {
  const approval: InviteApproval = {
    request_prompt: "Was spielst du gern?",
    message_required: true,
    request: null,
    retry_at: null,
  };
  remote.api.mockImplementation(async (path: string, options?: Call) => {
    if (options?.method === "POST") approval.request = "pending";
    if (options?.method === "DELETE") approval.request = null;
    if (options?.method) return { request: "pending" };
    expect(path).toBe(`/invites/${CODE}`);
    return {
      code: CODE,
      server: {
        id: "s1",
        name: "Spieleabend",
        icon_url: null,
        banner_url: null,
        description: "",
        member_count: 3,
      },
      expires_at: null,
      member: false,
      approval: { ...approval },
    };
  });
  await show(<InvitePage />);
  const message = page.getByRole("textbox", { name: "Was spielst du gern?" });
  const submit = page.getByRole("button", { name: "Beitritt anfragen" });
  await userEvent.click(submit);
  await expect.element(message).toHaveAttribute("aria-invalid", "true");
  expect(sent()).toEqual([]);

  await userEvent.fill(message, " Skat ");
  await userEvent.click(submit);
  await expect
    .element(page.getByRole("status"))
    .toMatchTextContent("Deine Anfrage wartet auf eine Antwort.");
  await expect.element(message).not.toBeInTheDocument();
  await userEvent.click(
    page.getByRole("button", { name: "Anfrage zurückziehen" }),
  );
  await expect.element(submit).toBeVisible();
  expect(sent()).toEqual([
    ["POST", `/invites/${CODE}/request`, { message: "Skat" }],
    ["DELETE", "/users/me/join-requests/s1", undefined],
  ]);
});

it("takes the approval at once, and the question with the save bar", async () => {
  const server = {
    id: "s1",
    name: "Spieleabend",
    role: "owner",
    join_approval: false,
    join_request_prompt: null,
    join_message_required: false,
  } as unknown as ServerDetail;
  remote.api.mockImplementation(async () => server);
  const { unmount } = await show(<JoinApprovalForm server={server} />);
  const question = page.getByRole("textbox", { name: "Frage an Anfragende" });
  const approval = page.getByRole("switch", {
    name: "Beitritt nur mit Freigabe",
  });
  await expect.element(approval).not.toBeChecked();
  await expect.element(question).not.toBeInTheDocument();
  await userEvent.click(approval);
  await expect
    .poll(sent)
    .toEqual([["PATCH", "/servers/s1", { join_approval: true }]]);
  await unmount();

  await show(<JoinApprovalForm server={{ ...server, join_approval: true }} />);
  await userEvent.fill(question, "x".repeat(201));
  const save = page.getByRole("button", { name: "Speichern" });
  await userEvent.click(save);
  await expect
    .element(question)
    .toHaveAccessibleDescription(/Die Frage ist zu lang/);
  expect(sent()).toHaveLength(1);

  await userEvent.fill(question, "Woher kennst du uns?");
  await userEvent.click(save);
  await expect
    .poll(() => sent().at(-1))
    .toEqual([
      "PATCH",
      "/servers/s1",
      { join_request_prompt: "Woher kennst du uns?" },
    ]);
});
