// The start of a server channel (GEL-103): the real message pane shows the
// channel's own lines under "Anfang des Kanals.", told whether the channel
// has no messages, in the empty list and above the oldest message alike.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { useSession } from "../auth/store.ts";
import type { Message } from "../messages/types.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

let history: Message[] = [];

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
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const url = new URL(String(input), location.href);
      const body =
        url.pathname === "/api/channels/c1/messages"
          ? { messages: history, has_more: false }
          : [];
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  history = [];
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

async function renderPane() {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canReact
          start={(empty) => <p>{empty ? "Leer" : "Mit Nachrichten"}</p>}
        />
      </div>
    </QueryClientProvider>,
  );
}

const start = () =>
  page.getByText("Anfang des Kanals.").element().parentElement!;

it("shows the channel's lines at the start of an empty channel", async () => {
  await renderPane();
  await expect.element(page.getByText("Leer")).toBeVisible();
  expect(start().textContent).toContain("Leer");
  await expect
    .element(page.getByText("Noch keine Nachrichten. Schreib die erste."))
    .toBeVisible();
});

it("shows them above the oldest message once there is one", async () => {
  history = [
    {
      id: "m1",
      channel_id: "c1",
      author: { id: "u2", name: "Bea", avatar_url: null },
      content: "Hallo",
      created_at: "2026-11-27T08:00:00.000Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
      revision: 1,
    },
  ];
  await renderPane();
  await expect.element(page.getByText("Hallo")).toBeVisible();
  await expect.element(page.getByText("Mit Nachrichten")).toBeVisible();
  expect(start().textContent).toContain("Mit Nachrichten");
});
