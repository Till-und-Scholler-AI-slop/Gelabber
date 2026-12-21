import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// The block list starts empty; a PUT blocks, or fails with `refusal`.
const server = vi.hoisted(() => ({ refusal: null as Error | null }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: async (_path: string, options?: { method?: string }) => {
    if (options?.method !== "PUT") return [];
    if (server.refusal) throw server.refusal;
    return undefined;
  },
}));

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { useConfirm } from "../components/confirm.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { clearToasts } from "../components/toasts.ts";
import { BlockButton } from "./BlockButton.tsx";

beforeEach(() => {
  server.refusal = null;
  useSession.setState({
    status: "authenticated",
    user: {
      id: "me",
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
  useConfirm.setState({ pending: null });
  clearToasts();
});

async function blockBob() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <BlockButton userId="bob" name="Bob" />
      <ConfirmHost />
      <Toasts />
    </QueryClientProvider>,
  );
  await page.getByRole("button", { name: "Blockieren" }).click();
  const question = page.getByRole("alertdialog", { name: "Bob blockieren?" });
  await expect
    .element(question.getByText(/Eine bestehende Freundschaft endet/))
    .toBeVisible();
  await question.getByRole("button", { name: "Blockieren" }).click();
}

// GEL-316: blocking says that it worked.
describe("blocking", () => {
  it("says the person is blocked once the server took it", async () => {
    await blockBob();
    await expect
      .element(page.getByRole("status").getByText("Bob blockiert."))
      .toBeVisible();
  });

  it("keeps the error and says nothing of a block the server refused", async () => {
    server.refusal = new ApiError("forbidden", 403, "");
    await blockBob();
    await expect
      .element(page.getByRole("alert").getByText(/^Nicht blockiert\./))
      .toBeVisible();
    await expect
      .element(page.getByText("Bob blockiert."))
      .not.toBeInTheDocument();
  });
});
