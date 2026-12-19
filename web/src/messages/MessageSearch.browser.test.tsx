// The header's search across a server or all DMs (GEL-137): the real message
// pane, whose server answers each of the three searches with other hits.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(["blocked"]),
}));

import { useSession } from "../auth/store.ts";
import { MessagePane } from "../components/MessagePane.tsx";
import type { WideSearch } from "./MessageSearch.tsx";
import { rememberSearchesWide } from "./searchScope.ts";
import type { Message } from "./types.ts";

const hit = (
  id: string,
  channel_id: string,
  author: string,
  minute: number,
): Message => ({
  id,
  channel_id,
  author: { id: author, name: author, avatar_url: null },
  content: `${id} snacks`,
  created_at: new Date(Date.UTC(2026, 10, 27, 8, minute)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
});

const here = hit("here", "c1", "Bea", 5);
const there = hit("there", "c2", "Cem", 6);
const older = hit("older", "c3", "Bea", 1);
const folded = hit("folded", "c2", "blocked", 4);

/** The searches the pane made: path and cursor. */
let searches: string[] = [];

function answer(url: URL): unknown {
  if (!url.pathname.endsWith("/messages/search"))
    return url.pathname === "/api/channels/c1/messages"
      ? { messages: [], has_more: false }
      : [];
  const before = url.searchParams.get("before");
  searches.push(url.pathname + (before ? ` before ${before}` : ""));
  if (url.pathname === "/api/channels/c1/messages/search")
    return { messages: [here], has_more: false };
  return before
    ? { messages: [older], has_more: false }
    : { messages: [folded, here, there], has_more: true };
}

beforeEach(() => {
  searches = [];
  rememberSearchesWide(true);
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
    vi.fn((input: RequestInfo | URL) =>
      Promise.resolve(
        new Response(
          JSON.stringify(answer(new URL(String(input), location.href))),
          { headers: { "Content-Type": "application/json" } },
        ),
      ),
    ),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  rememberSearchesWide(true);
});

const open = vi.fn<WideSearch["open"]>();

function renderPane(scope: WideSearch["scope"] | null) {
  open.mockClear();
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>eins</h1>}
          channelId="c1"
          channelName="eins"
          path="/servers/s1/c1"
          canSend
          canReact
          peer={
            scope?.in === "dms" ? { name: "Bea", avatar_url: null } : undefined
          }
          wideSearch={
            scope
              ? {
                  scope,
                  place: (message) => `#${message.channel_id}`,
                  open,
                }
              : undefined
          }
        />
      </div>
    </QueryClientProvider>,
  );
}

const hitOf = (message: Message) =>
  page.getByRole("button", {
    name: `Zur Nachricht von ${message.author.name} in #${message.channel_id}: ${message.content}`,
  });
const scopeOf = (name: string) => page.getByRole("radio", { name });

describe("search across conversations", () => {
  it("covers the server first, names each hit's channel and pages on", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await page
      .getByRole("searchbox", { name: "Auf diesem Server suchen" })
      .fill("snacks");
    await expect.element(hitOf(there)).toBeVisible();
    await expect
      .element(hitOf(there).getByText("#c2", { exact: true }))
      .toBeVisible();
    await expect.element(scopeOf("Dieser Server")).toBeChecked();
    await page.getByRole("button", { name: "Ältere Treffer" }).click();
    await expect.element(hitOf(older)).toBeVisible();
    expect(searches).toEqual([
      "/api/servers/s1/messages/search",
      `/api/servers/s1/messages/search before ${folded.created_at}|folded`,
    ]);
  });

  it("opens a hit of another channel there", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await page.getByRole("searchbox").fill("snacks");
    await hitOf(there).click();
    expect(open).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ id: "there", channel_id: "c2" }),
    );
  });

  it("switches to the open channel and remembers it", async () => {
    const screen = await renderPane({ in: "server", serverId: "s1" });
    await page.getByRole("searchbox").fill("snacks");
    await expect.element(hitOf(there)).toBeVisible();
    await scopeOf("Dieser Kanal").click();
    await expect.element(hitOf(there)).not.toBeInTheDocument();
    await expect.element(hitOf(here)).toBeVisible();
    await screen.unmount();
    await renderPane({ in: "server", serverId: "s2" });
    await expect
      .element(
        page.getByRole("searchbox", { name: "In dieser Unterhaltung suchen" }),
      )
      .toBeVisible();
  });

  it("folds what a blocked person wrote until it is asked for", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await page.getByRole("searchbox").fill("snacks");
    await expect.element(page.getByText("Blockierte Nachricht")).toBeVisible();
    await expect.element(hitOf(folded)).not.toBeInTheDocument();
    await page.getByRole("button", { name: "Anzeigen", exact: true }).click();
    await expect.element(hitOf(folded)).toBeVisible();
  });

  it("covers all DMs, or with Strg+F the open conversation", async () => {
    await renderPane({ in: "dms" });
    const all = page.getByRole("searchbox", {
      name: "In allen Direktnachrichten suchen",
    });
    const one = page.getByRole("searchbox", {
      name: "In dieser Unterhaltung suchen",
    });
    await userEvent.keyboard("{Control>}f{/Control}");
    await expect.element(one).toHaveFocus();
    await userEvent.keyboard("{Control>}{Shift>}F{/Shift}{/Control}");
    await expect.element(all).toHaveFocus();
    await all.fill("snacks");
    await expect.element(hitOf(there)).toBeVisible();
    await expect.element(scopeOf("Alle Direktnachrichten")).toBeChecked();
    await userEvent.keyboard("{Control>}f{/Control}");
    await expect.element(scopeOf("Diese Unterhaltung")).toBeChecked();
    expect(searches).toEqual([
      "/api/dms/messages/search",
      "/api/channels/c1/messages/search",
    ]);
  });

  it("asks for a shortcut's scope once, not for good", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await userEvent.keyboard("{Control>}f{/Control}");
    await expect
      .element(
        page.getByRole("searchbox", { name: "In dieser Unterhaltung suchen" }),
      )
      .toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect
      .element(
        page.getByRole("searchbox", { name: "Auf diesem Server suchen" }),
      )
      .toBeVisible();
  });

  it("stays in the channel where nothing wider can be searched", async () => {
    await renderPane(null);
    await page.getByRole("searchbox").fill("snacks");
    await expect
      .element(
        page.getByRole("button", {
          name: "Zur Nachricht von Bea: here snacks",
        }),
      )
      .toBeVisible();
    expect(page.getByRole("radio").elements()).toHaveLength(0);
    expect(searches).toEqual(["/api/channels/c1/messages/search"]);
  });
});
