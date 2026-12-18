import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import { ReactionNoticeSetting } from "./ReactionNoticeSetting.tsx";
// The settings page's styles, which draw the cards.
import "../pages/settings.css";

const server = vi.hoisted(() => ({ api: vi.fn() }));
/** The account's switches as the server keeps them before the change. */
const STORED = { hide_content: false, reactions: "dms", live_notices: true };
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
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
afterEach(() => {
  server.api.mockReset();
  useSession.setState({ status: "anonymous", user: null });
});

// GEL-231: Settings › Notifications, "Reaktionen auf meine Nachrichten".
// A new account starts at its default, and the choice goes to the server
// with the account's other switch.
it("starts at direct messages and saves another choice for the account", async () => {
  server.api.mockImplementation(
    async (_path: string, options?: { method?: string; body?: unknown }) =>
      options?.method === "PUT"
        ? { ...STORED, ...(options.body as object) }
        : STORED,
  );
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <ReactionNoticeSetting />
    </QueryClientProvider>,
  );
  const dms = page.getByRole("radio", { name: "In Direktnachrichten" });
  const all = page.getByRole("radio", { name: "Überall" });
  await expect.element(dms).toBeChecked();
  await expect
    .element(page.getByRole("radio", { name: "Aus" }))
    .not.toBeChecked();
  await all.click();
  await expect.element(all).toBeChecked();
  expect(server.api).toHaveBeenCalledWith("/notification-privacy", {
    method: "PUT",
    body: { hide_content: false, reactions: "all" },
  });
  await expect.element(page.getByText("Gespeichert.")).toBeVisible();
});
