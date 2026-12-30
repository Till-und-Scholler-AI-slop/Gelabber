// "Server beitreten" (GEL-119): what a code or link leads to is shown before
// anyone joins, a code that does not work stays in the field, and there is a
// way to Entdecken and to an invite of another instance.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AnchorHTMLAttributes, ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import type { DirectoryStatus } from "../discover/types.ts";
import type { InvitePreview } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  navigate: vi.fn(),
  previewInvite: vi.fn(),
  joinInvite: vi.fn(),
  requestInvite: vi.fn(),
  withdrawRequest: vi.fn(),
  directory: undefined as DirectoryStatus | undefined,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    onClick,
    ...rest
  }: AnchorHTMLAttributes<HTMLAnchorElement> & { to: string }) => (
    <a
      href={to}
      onClick={(event) => {
        event.preventDefault();
        onClick?.(event);
      }}
      {...rest}
    />
  ),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  previewInvite: fixture.previewInvite,
  joinInvite: fixture.joinInvite,
  requestInvite: fixture.requestInvite,
}));
vi.mock("../discover/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/api.ts")>()),
  withdrawRequest: fixture.withdrawRequest,
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: fixture.directory }),
}));

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { signIn } from "../auth/session.testing.ts";
import { useInstallation } from "../pwa/install.ts";
import { setQueryScope } from "../queryClient.ts";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";
import { JoinServerForm } from "./JoinServerForm.tsx";

const CODE = "k7xm2pqrstuv";
const invite = (more: Partial<InvitePreview> = {}) =>
  ({
    code: CODE,
    server: {
      id: "s1",
      name: "Spieleabend",
      icon_url: null,
      banner_url: null,
      description: "Jeden Freitag ein Spiel.",
      member_count: 3,
    },
    expires_at: null,
    member: false,
    ...more,
  }) as InvitePreview;
const gone = new ApiError("invite_invalid", 410, "gone");

const open = vi.spyOn(window, "open").mockReturnValue(null);
const onLeave = vi.fn();
beforeEach(() => {
  open.mockClear();
  onLeave.mockReset();
  for (const call of [
    fixture.navigate,
    fixture.previewInvite,
    fixture.joinInvite,
    fixture.requestInvite,
    fixture.withdrawRequest,
  ])
    call.mockReset();
  fixture.previewInvite.mockResolvedValue(invite());
  fixture.joinInvite.mockResolvedValue(
    fakeServerDetail({ id: "s1", name: "Spieleabend", owner_id: "u2" }),
  );
  fixture.directory = undefined;
  useInstallation.setState({ desktop: null });
  signIn("u1", "Mira");
  setQueryScope("u1", scopeGeneration());
});

const field = page.getByLabelText("Einladungslink oder Code");
const submit = page.getByRole("button", { name: "Beitreten", exact: true });
const discover = page.getByRole("link", { name: "Server entdecken" });

const show = async (
  props: Partial<ComponentProps<typeof JoinServerForm>> = {},
) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const form = () => (
    <QueryClientProvider client={client}>
      <JoinServerForm onLeave={onLeave} {...props} />
    </QueryClientProvider>
  );
  const screen = await render(form());
  return () => screen.rerender(form());
};
const opened = () =>
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId",
    params: { serverId: "s1" },
  });

describe("an invite", () => {
  it("keeps the button in place as the server it leads to appears", async () => {
    let answer!: (found: InvitePreview) => void;
    fixture.previewInvite.mockReturnValue(
      new Promise<InvitePreview>((resolve) => {
        answer = resolve;
      }),
    );
    fixture.directory = { enabled: true } as DirectoryStatus;
    await show({ code: CODE });
    const top = () => submit.element().getBoundingClientRect().top;
    const before = top();
    answer(invite());
    await expect.element(page.getByText("3 Mitglieder")).toBeVisible();
    expect(top()).toBe(before);
  });

  it("shows the server it leads to, then joins and opens it", async () => {
    await show();
    await field.fill(`${location.origin}/invite/${CODE}`);
    const server = page.getByRole("status").filter({ hasText: "Spieleabend" });
    await expect
      .element(server.getByText("Jeden Freitag ein Spiel."))
      .toBeVisible();
    await expect.element(server.getByText("3 Mitglieder")).toBeVisible();
    expect(fixture.joinInvite).not.toHaveBeenCalled();
    await submit.click();
    await expect.poll(() => onLeave).toHaveBeenCalledOnce();
    expect(fixture.joinInvite.mock.lastCall?.[0]).toBe(CODE);
    opened();
  });

  it("joins once the server is known when submitted before", async () => {
    let answer: (found: InvitePreview) => void = () => {};
    fixture.previewInvite.mockReturnValue(
      new Promise<InvitePreview>((resolve) => {
        answer = resolve;
      }),
    );
    await show({ code: CODE });
    await submit.click();
    await expect
      .element(page.getByRole("button", { name: "Beitreten …" }))
      .toBeVisible();
    expect(fixture.joinInvite).not.toHaveBeenCalled();
    answer(invite());
    await expect.poll(() => onLeave).toHaveBeenCalledOnce();
    expect(fixture.previewInvite).toHaveBeenCalledOnce();
    expect(fixture.joinInvite).toHaveBeenCalledOnce();
    opened();
  });

  it("joins nothing when the code changed after the submit", async () => {
    let answer: (found: InvitePreview) => void = () => {};
    fixture.previewInvite.mockReturnValueOnce(
      new Promise<InvitePreview>((resolve) => {
        answer = resolve;
      }),
    );
    await show({ code: CODE });
    await submit.click();
    await field.fill("abcd2345efgh");
    await expect.element(page.getByText("Spieleabend")).toBeVisible();
    answer(invite());
    await expect.element(submit).toBeEnabled();
    expect(fixture.joinInvite).not.toHaveBeenCalled();
  });

  it("only opens a server one is in", async () => {
    fixture.previewInvite.mockResolvedValue(invite({ member: true }));
    await show({ code: CODE });
    await page.getByRole("button", { name: "Zum Server" }).click();
    expect(fixture.joinInvite).not.toHaveBeenCalled();
    opened();
  });

  it("keeps a code that no longer works, with the reason at the field", async () => {
    fixture.previewInvite.mockRejectedValue(gone);
    await show({ code: CODE });
    await expect
      .element(field)
      .toHaveAccessibleDescription("Dieser Link gilt nicht mehr.");
    await expect.element(field).toHaveValue(CODE);
    expect(onLeave).not.toHaveBeenCalled();
    // Another code starts afresh.
    fixture.previewInvite.mockResolvedValue(invite());
    await field.fill("abcd2345efgh");
    await expect.element(field).not.toHaveAttribute("aria-invalid", "true");
    await expect.element(page.getByText("Spieleabend")).toBeVisible();
  });

  it("keeps the code when the link was used up before the click", async () => {
    fixture.joinInvite.mockRejectedValue(gone);
    await show({ code: CODE });
    await expect.element(page.getByText("Spieleabend")).toBeVisible();
    await submit.click();
    await expect
      .element(field)
      .toHaveAccessibleDescription("Dieser Link gilt nicht mehr.");
    await expect.element(field).toHaveValue(CODE);
  });

  it("tells someone banned why (GEL-118)", async () => {
    fixture.previewInvite.mockRejectedValue(
      new ApiError("banned", 403, "banned", {}, null, {
        error: "banned",
        reason: "Spam",
      }),
    );
    await show({ code: CODE });
    await expect.element(page.getByText("Grund: Spam")).toBeVisible();
    await expect.element(field).toHaveAttribute("aria-invalid", "true");
  });

  it("asks to join where the owner decides (GEL-153)", async () => {
    const asking = (request: "pending" | null) =>
      invite({
        approval: {
          request_prompt: "Was spielst du gern?",
          message_required: true,
          request,
          retry_at: null,
        },
      });
    fixture.previewInvite.mockResolvedValue(asking(null));
    fixture.requestInvite.mockImplementation(async () => {
      fixture.previewInvite.mockResolvedValue(asking("pending"));
      return { request: "pending" };
    });
    await show({ code: CODE });
    const answer = page.getByRole("textbox", { name: "Was spielst du gern?" });
    const send = page.getByRole("button", { name: "Anfrage senden" });
    await expect.element(submit).not.toBeInTheDocument();
    // The owner wants an answer: nothing goes out without one.
    await expect.element(send).toHaveAttribute("aria-disabled", "true");
    await answer.fill(" Skat ");
    await send.click();
    const withdraw = page.getByRole("button", { name: "Anfrage zurückziehen" });
    await expect.element(withdraw).toBeVisible();
    expect(fixture.requestInvite.mock.calls).toEqual([[CODE, "Skat"]]);

    fixture.withdrawRequest.mockImplementation(async () => {
      fixture.previewInvite.mockResolvedValue(asking(null));
    });
    await withdraw.click();
    await expect.element(send).toBeVisible();
    expect(fixture.withdrawRequest.mock.calls).toEqual([["s1"]]);
  });

  it("says from when a declined person may ask again", async () => {
    fixture.previewInvite.mockResolvedValue(
      invite({
        approval: {
          request_prompt: null,
          message_required: false,
          request: "declined",
          retry_at: "2026-12-29T10:00:00Z",
        },
      }),
    );
    await show({ code: CODE });
    await expect
      .element(page.getByText("29. Dezember 2026", { exact: false }))
      .toBeVisible();
    await expect.element(page.getByRole("button")).not.toBeInTheDocument();
  });

  it("goes on in the desktop app only where a link was followed (GEL-312)", async () => {
    useInstallation.setState({ desktop: "linux" });
    await show({ code: CODE });
    await expect
      .element(page.getByRole("link", { name: "In der Desktop-App öffnen" }))
      .toHaveAttribute("href", `gelabber://${location.host}/invite/${CODE}`);
  });

  it("leads a template link to its page", async () => {
    await show();
    await field.fill(`${location.origin}/template/${CODE}`);
    await page.getByRole("button", { name: "Weiter" }).click();
    expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
      to: "/template/$code",
      params: { code: CODE },
    });
  });
});

describe("the join form", () => {
  it("links to Entdecken only once the directory is known to be on", async () => {
    const again = await show();
    await expect.element(field).toBeVisible();
    await expect.element(discover).not.toBeInTheDocument();
    fixture.directory = { enabled: false, languages: [], topics: [] };
    await again();
    await expect.element(discover).not.toBeInTheDocument();
    fixture.directory = { enabled: true, languages: [], topics: [] };
    await again();
    await expect.element(discover).toHaveAttribute("href", "/discover");
    await discover.click();
    expect(onLeave).toHaveBeenCalledOnce();
  });

  it("opens an invite of another instance in a new tab, on a click", async () => {
    await show();
    await field.fill(`https://other.example/invite/${CODE}?from=chat`);
    await userEvent.keyboard("{Enter}");
    const button = page.getByRole("button", {
      name: "other.example im Browser öffnen",
    });
    await expect.element(button).toBeVisible();
    await expect
      .element(field)
      .toHaveAccessibleDescription(
        "Dieser Link gehört zu einer anderen Adresse.",
      );
    expect(open).not.toHaveBeenCalled();
    await button.click();
    expect(open).toHaveBeenCalledExactlyOnceWith(
      `https://other.example/invite/${CODE}`,
      "_blank",
      "noopener,noreferrer",
    );
    expect(fixture.navigate).not.toHaveBeenCalled();
    // Another input takes the button away with the error.
    await field.fill("https://other.example/");
    await expect.element(button).not.toBeInTheDocument();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveAttribute("aria-invalid", "true");
    await expect.element(button).not.toBeInTheDocument();
  });
});
