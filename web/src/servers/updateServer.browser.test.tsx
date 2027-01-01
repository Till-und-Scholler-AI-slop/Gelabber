// A failed change of the server settings leaves alone what reached the server
// meanwhile (GEL-821).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const answer = vi.hoisted(() => ({
  refuse: undefined as ((error: Error) => void) | undefined,
}));
vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  updateServer: () =>
    new Promise((_resolve, reject) => {
      answer.refuse = reject;
    }),
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { applyMemberJoined, serverKeys, useUpdateServer } from "./queries.ts";
import type { Member, ServerDetail } from "./types.ts";

function Rename() {
  const update = useUpdateServer("s1");
  return (
    <button type="button" onClick={() => update.mutate({ name: "Neu" })}>
      Umbenennen
    </button>
  );
}

afterEach(() => {
  clearToasts();
  useSession.setState({ status: "unknown", user: null });
});

async function rename() {
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", email: "ada@example.com", name: "Ada" } as never,
  });
  const client = new QueryClient();
  const key = serverKeys.detail("u1", scopeGeneration(), "s1");
  client.setQueryData(key, { id: "s1", name: "Alt", members: [] });
  await render(
    <QueryClientProvider client={client}>
      <Rename />
    </QueryClientProvider>,
  );
  await userEvent.click(page.getByRole("button", { name: "Umbenennen" }));
  const shown = () => client.getQueryData<ServerDetail>(key)!;
  await expect.poll(() => shown().name).toBe("Neu");
  return {
    client,
    shown,
    stale: () => client.getQueryState(key)!.isInvalidated,
    refused: async () => {
      answer.refuse!(new Error("offline"));
      await expect.poll(() => useToasts.getState().toasts).toHaveLength(1);
    },
  };
}

it("goes back to the old name", async () => {
  const { shown, refused } = await rename();
  await refused();
  expect(shown().name).toBe("Alt");
});

it("keeps a member who joined meanwhile, and reads the server again", async () => {
  const { client, shown, stale, refused } = await rename();
  applyMemberJoined(client, "u1", scopeGeneration(), "s1", {
    user_id: "paul",
  } as Member);
  await refused();
  expect(shown().members).toHaveLength(1);
  await expect.poll(stale).toBe(true);
});
