// GEL-316: a reply's quote of someone the reader blocks folds like their
// messages, on servers only; "Anzeigen" opens that one quote.
import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import type { BlockedUser } from "../blocks/types.ts";
import type { Message } from "../messages/types.ts";
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";
import { renderMessagePane } from "./messagePane.testing.tsx";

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
  signIn("u1", "Ada");
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const { pathname } = new URL(String(input), location.href);
      const body =
        pathname === "/api/channels/c1/messages"
          ? { messages: history, has_more: false }
          : [];
      return Promise.resolve(Response.json(body));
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
  await renderMessagePane(
    { peer: dm ? { id: "u2", name: "Bea", avatar_url: null } : undefined },
    { client },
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
