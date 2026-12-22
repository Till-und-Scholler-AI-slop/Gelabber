// GEL-316: a reply's quote of someone the reader blocks folds like their
// messages, on servers only; "Anzeigen" opens that one quote.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import type { BlockedUser } from "../blocks/types.ts";
import type { Message } from "../messages/types.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

const cleo: BlockedUser = {
  id: "u3",
  name: "Cleo",
  avatar_url: null,
  created_at: "2026-12-01T00:00:00.000Z",
};
/** Bea answers something Cleo wrote, twice. */
const answer = (id: string, content: string): Message => ({
  id,
  channel_id: "c1",
  revision: 1,
  author: { id: "u2", name: "Bea", avatar_url: null },
  content,
  created_at: `2026-11-27T08:00:0${id.length}.000Z`,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  reply: {
    id: "m0",
    deleted: false,
    author: { id: cleo.id, name: cleo.name },
    excerpt: "Geheimnis",
  },
});
const history = [answer("m1", "Stimmt"), answer("m22", "Genau")];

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
      const { pathname } = new URL(String(input), location.href);
      const body =
        pathname === "/api/channels/c1/messages"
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
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

let client: QueryClient;
const blocks = () => blockKeys.list("u1", scopeGeneration());

/** The pane of a server channel, or of a DM with `peer`, Cleo blocked. */
async function pane(dm = false) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  client.setQueryData(blocks(), [cleo]);
  await render(
    <QueryClientProvider client={client}>
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canReact
          peer={dm ? { id: "u2", name: "Bea", avatar_url: null } : undefined}
        />
      </div>
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Genau")).toBeVisible();
}

const folded = () => page.getByText("Antwort auf eine blockierte Nachricht");
const quote = () => page.getByRole("button", { name: /^Antwort auf Cleo/ });

it("folds the quote on a server until it is shown, one quote at a time", async () => {
  await pane();
  await expect.element(folded().first()).toBeVisible();
  expect(folded().elements()).toHaveLength(2);
  expect(page.getByText("Geheimnis").elements()).toHaveLength(0);

  await page.getByRole("button", { name: "Anzeigen" }).first().click();
  await expect.element(page.getByText("Geheimnis")).toBeVisible();
  expect(folded().elements()).toHaveLength(1);
});

it("shows the quotes again once the block is lifted", async () => {
  await pane();
  await expect.element(folded().first()).toBeVisible();
  client.setQueryData(blocks(), []);
  await expect.element(folded()).not.toBeInTheDocument();
  expect(page.getByText("Geheimnis").elements()).toHaveLength(2);
});

it("folds nothing in a DM", async () => {
  await pane(true);
  expect(page.getByText("Geheimnis").elements()).toHaveLength(2);
  expect(folded().elements()).toHaveLength(0);
  expect(quote().elements()).toHaveLength(2);
});
