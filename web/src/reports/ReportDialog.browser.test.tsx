import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({
  api: vi.fn(),
  blocked: [] as { id: string; name: string }[],
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useToasts } from "../components/toasts.ts";
import { ReportDialog } from "./ReportDialog.tsx";
import type { ReportTarget } from "./types.ts";
import { signIn } from "../auth/session.testing.ts";

beforeEach(() => {
  sent.blocked = [];
  sent.api.mockReset();
  sent.api.mockImplementation(async (path: string) => {
    if (path === "/users/me/blocks")
      return sent.blocked.map((person) => ({
        ...person,
        avatar_url: null,
        created_at: "2026-12-01T00:00:00Z",
      }));
    if (path.endsWith("/reports") || path.endsWith("/flags"))
      return { id: "r1", created_at: "2026-12-16T12:00:00Z" };
    return undefined;
  });
  signIn("ada", "Ada");
});

async function report(target: ReportTarget, to?: string) {
  const onClose = vi.fn();
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <ReportDialog target={target} onClose={onClose} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
  if (to) await userEvent.click(page.getByRole("radio", { name: to }));
  await userEvent.click(page.getByRole("radio", { name: "Belästigung" }));
  await userEvent.click(page.getByRole("button", { name: "Melden" }));
  return onClose;
}

const thanks = () => page.getByText("Danke, der Betreiber sieht es sich an.");

describe("reporting a message or a person", () => {
  it("files a message's report, thanks, and offers to block its author", async () => {
    const onClose = await report({
      kind: "message",
      id: "m1",
      author: { id: "bea", name: "Bea" },
      excerpt: "Kauft billige Uhren!",
      to: ["operator"],
    });
    await expect.element(thanks()).toBeVisible();
    expect(sent.api).toHaveBeenCalledWith("/messages/m1/reports", {
      method: "POST",
      body: { reason: "harassment" },
    });
    await userEvent.click(page.getByRole("button", { name: "Bea blockieren" }));
    await userEvent.click(
      page
        .getByRole("alertdialog", { name: "Bea blockieren?" })
        .getByRole("button", { name: "Blockieren" }),
    );
    await expect.poll(() => onClose.mock.calls.length).toBe(1);
    expect(sent.api).toHaveBeenCalledWith("/users/me/blocks/bea", {
      method: "PUT",
    });
  });

  it("keeps its button off until a reason is chosen, and Enter says so", async () => {
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <ReportDialog
          target={{ kind: "account", id: "bea", name: "Bea" }}
          onClose={vi.fn()}
        />
      </QueryClientProvider>,
    );
    const send = page.getByRole("button", { name: "Melden" });
    await expect.element(send).toHaveAttribute("aria-disabled", "true");
    (send.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByText("Wähle einen Grund.")).toBeVisible();
    expect(sent.api).not.toHaveBeenCalled();
    await userEvent.click(page.getByRole("radio", { name: "Belästigung" }));
    await expect.element(send).not.toHaveAttribute("aria-disabled");
  });

  it("files a person's report, with no block offer for someone blocked already", async () => {
    sent.blocked = [{ id: "bea", name: "Bea" }];
    const onClose = await report({ kind: "account", id: "bea", name: "Bea" });
    await expect.element(thanks()).toBeVisible();
    expect(sent.api).toHaveBeenCalledWith("/users/bea/reports", {
      method: "POST",
      body: { reason: "harassment" },
    });
    await expect
      .element(page.getByRole("button", { name: "Bea blockieren" }))
      .not.toBeInTheDocument();
    await userEvent.click(
      page.getByRole("button", { name: "Schließen" }).last(),
    );
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("names the server a person was seen in (GEL-94)", async () => {
    await report({ kind: "account", id: "bea", name: "Bea", server: "s1" });
    await expect.element(thanks()).toBeVisible();
    expect(sent.api).toHaveBeenCalledWith("/users/bea/reports", {
      method: "POST",
      body: { reason: "harassment", server_id: "s1" },
    });
  });

  it("closes after a server's report, which has nobody to block", async () => {
    const onClose = await report({
      kind: "server",
      id: "s1",
      name: "Filmclub",
    });
    await expect.poll(() => onClose.mock.calls.length).toBe(1);
    expect(sent.api).toHaveBeenCalledWith("/servers/s1/reports", {
      method: "POST",
      body: { reason: "harassment" },
    });
  });
});

describe("a message in a server (GEL-136)", () => {
  const target: ReportTarget = {
    kind: "message",
    id: "m1",
    author: { id: "bea", name: "Bea" },
    excerpt: "Kauft billige Uhren!",
    to: ["moderators", "operator"],
  };

  it("goes to the server's moderators, with thanks in a toast", async () => {
    const onClose = await report(target);
    await expect.poll(() => onClose.mock.calls.length).toBe(1);
    expect(sent.api).toHaveBeenCalledWith("/messages/m1/flags", {
      method: "POST",
      body: { reason: "harassment" },
    });
    expect(sent.api).not.toHaveBeenCalledWith(
      "/messages/m1/reports",
      expect.anything(),
    );
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toContain(
      "Danke, die Moderation sieht es sich an.",
    );
  });

  it("goes to the operator when chosen", async () => {
    await report(target, "Betreiber von Gelabber");
    await expect.element(thanks()).toBeVisible();
    expect(sent.api).toHaveBeenCalledWith("/messages/m1/reports", {
      method: "POST",
      body: { reason: "harassment" },
    });
  });
});
