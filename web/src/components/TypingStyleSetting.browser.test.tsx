import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { TypingStyleSetting } from "./TypingStyleSetting.tsx";

const server = vi.hoisted(() => ({ api: vi.fn() }));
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

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TypingStyleSetting />
    </QueryClientProvider>,
  );
const radio = (name: string) => page.getByRole("radio", { name, exact: true });

// GEL-81: Settings › Chat, "Meine Tippanzeige".
it("starts at the account's style and saves another one", async () => {
  let stored = { style: "dots" };
  server.api.mockImplementation(
    async (_path: string, options?: { method?: string; body?: unknown }) => {
      if (options?.method === "PUT") stored = options.body as typeof stored;
      return stored;
    },
  );
  await show();
  await expect.element(radio("Punkte")).toBeChecked();
  await expect.element(radio("Stehende Punkte")).not.toBeChecked();
  await radio("Pulsieren").click();
  await expect.element(page.getByText("Gespeichert.")).toBeVisible();
  await expect.element(radio("Pulsieren")).toBeChecked();
  expect(stored).toEqual({ style: "pulse" });
});

it("goes back to the stored style when the change is not saved", async () => {
  server.api.mockImplementation(
    async (_path: string, options?: { method?: string }) => {
      if (options?.method === "PUT") throw new ApiError("internal", 500, "");
      return { style: "still" };
    },
  );
  await show();
  await expect.element(radio("Stehende Punkte")).toBeChecked();
  await radio("Punkte").click();
  await expect.element(page.getByText(/^Nicht gespeichert/)).toBeVisible();
  await expect.element(radio("Stehende Punkte")).toBeChecked();
});

// remove in v0.24
it("is not there on a v0.22 server, which has no styles", async () => {
  server.api.mockRejectedValue(new ApiError("not_found", 404, ""));
  await show();
  await expect.poll(() => document.querySelector("fieldset")).toBeNull();
  expect(server.api).toHaveBeenCalledTimes(1);
});
