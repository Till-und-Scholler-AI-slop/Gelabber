// The header's search across a server or all DMs (GEL-137): the real message
// pane, whose server answers each of the three searches with other hits.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(["blocked"]),
}));

import type { WideSearch } from "./MessageSearch.tsx";
import { requestSearch } from "./searchRequest.ts";
import { rememberSearchesWide } from "./searchScope.ts";
import type { Message } from "./types.ts";
import { signIn } from "../auth/session.testing.ts";
import { renderMessagePane } from "../components/messagePane.testing.tsx";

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

const inPictures: Message = {
  ...hit("files", "c1", "Cem", 7),
  content: "",
  attachments: [
    {
      id: "a1",
      filename: "pizza.png",
      content_type: "image/png",
      size: 2048,
      width: 1200,
      height: 900,
      // One that loads: after a 404 the hit says so in its place.
      preview_url:
        "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==",
    },
    {
      id: "a2",
      filename: "notizen.pdf",
      content_type: "application/pdf",
      size: 4096,
    },
  ],
};

/** The searches the pane made: path and cursor. */
let searches: string[] = [];
/** What each of them asked for besides. */
let asked: Record<string, string>[] = [];

function answer(url: URL): unknown {
  if (!url.pathname.endsWith("/messages/search"))
    return url.pathname === "/api/channels/c1/messages"
      ? { messages: [], has_more: false }
      : [];
  const before = url.searchParams.get("before");
  const after = url.searchParams.get("after");
  const cursor = before ? ` before ${before}` : after ? ` after ${after}` : "";
  searches.push(url.pathname + cursor);
  const rest = Object.fromEntries(
    [...url.searchParams].filter(
      ([key]) => !["limit", "before", "after"].includes(key),
    ),
  );
  asked.push(rest);
  if (rest.has === "image")
    return { messages: [inPictures], has_more: false, total: 1, matched: [] };
  if (rest.sort === "oldest")
    return after
      ? { messages: [there], has_more: false, matched: ["snacks"] }
      : {
          messages: [older, here],
          has_more: true,
          total: 1001,
          matched: ["snacks"],
        };
  if (url.pathname === "/api/channels/c1/messages/search")
    return { messages: [here], has_more: false, total: 1, matched: ["snacks"] };
  return before
    ? { messages: [older], has_more: false, matched: ["snacks"] }
    : {
        messages: [folded, here, there],
        has_more: true,
        total: 4,
        matched: ["snacks"],
      };
}

beforeEach(() => {
  searches = [];
  asked = [];
  rememberSearchesWide(true);
  signIn("u1", "Ada");
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) =>
      Promise.resolve(
        Response.json(answer(new URL(String(input), location.href))),
      ),
    ),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  rememberSearchesWide(true);
});

const open = vi.fn<WideSearch["open"]>();

const PEOPLE = [
  { id: "p-bea", name: "Bea", username: "bea" },
  { id: "p-ben", name: "Ben Berg", username: "ben.b" },
  { id: "p-cem", name: "Cem", username: "cem" },
];

function renderPane(
  scope: WideSearch["scope"] | null,
  hidden?: WideSearch["hidden"],
) {
  open.mockClear();
  return renderMessagePane({
    channelName: "eins",
    path: "/servers/s1/c1",
    peer:
      scope?.in === "dms"
        ? { id: "u2", name: "Bea", avatar_url: null }
        : undefined,
    wideSearch: scope
      ? {
          scope,
          place: (message) => `#${message.channel_id}`,
          open,
          members: PEOPLE,
          hidden,
        }
      : undefined,
  });
}

const openSearch = () =>
  page.getByRole("button", { name: "Suche", exact: true }).click();
/** A choice under the field, such as "Bereich": its word says what holds. */
const choice = (label: string) =>
  page.getByRole("button", { name: new RegExp(`^${label}: `) });
const choose = async (label: string, name: string) => {
  await choice(label).click();
  await page.getByRole("menuitemradio", { name }).click();
};

/** A filter that stands in the field, by the button that drops it. */
const markOf = (filter: string) =>
  page.getByRole("button", { name: `Filter „${filter}“ entfernen` });

const hitOf = (message: Message) =>
  page.getByRole("button", {
    name: `Zur Nachricht von ${message.author.name} in #${message.channel_id}: ${message.content}`,
  });
const scopeIs = (name: string) =>
  expect.element(choice("Bereich")).toHaveTextContent(name);

describe("search across conversations", () => {
  // GEL-264
  it("shows only where a hit behind an unconfirmed content warning is", async () => {
    await renderPane(
      { in: "server", serverId: "s1" },
      (message) => message.channel_id === "c2",
    );
    await openSearch();
    await page
      .getByRole("searchbox", { name: "Auf diesem Server suchen" })
      .fill("snacks");
    await expect.element(hitOf(here)).toBeVisible();
    const hidden = page.getByRole("button", {
      name: "Zur Nachricht von Cem in #c2: Wird erst angezeigt, wenn du den Kanal öffnest.",
    });
    await expect.element(hidden).toBeVisible();
    expect(document.body.textContent).not.toContain(there.content);
    await hidden.click();
    expect(open).toHaveBeenCalledExactlyOnceWith(there);
  });

  it("covers the server first, names each hit's channel and pages on", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await page
      .getByRole("searchbox", { name: "Auf diesem Server suchen" })
      .fill("snacks");
    await expect.element(hitOf(there)).toBeVisible();
    await expect
      .element(hitOf(there).getByText("#c2", { exact: true }))
      .toBeVisible();
    await scopeIs("Dieser Server");
    await page.getByRole("button", { name: "Ältere Treffer" }).click();
    await expect.element(hitOf(older)).toBeVisible();
    expect(searches).toEqual([
      "/api/servers/s1/messages/search",
      `/api/servers/s1/messages/search before ${folded.created_at}|folded`,
    ]);
  });

  it("opens a hit of another channel there", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await page.getByRole("searchbox").fill("snacks");
    await hitOf(there).click();
    expect(open).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ id: "there", channel_id: "c2" }),
    );
  });

  it("switches to the open channel and remembers it", async () => {
    const screen = await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await page.getByRole("searchbox").fill("snacks");
    await expect.element(hitOf(there)).toBeVisible();
    await choose("Bereich", "Dieser Kanal");
    await expect.element(hitOf(there)).not.toBeInTheDocument();
    await expect.element(hitOf(here)).toBeVisible();
    await screen.unmount();
    await renderPane({ in: "server", serverId: "s2" });
    await openSearch();
    await expect
      .element(
        page.getByRole("searchbox", { name: "In dieser Unterhaltung suchen" }),
      )
      .toBeVisible();
  });

  it("folds what a blocked person wrote until it is asked for", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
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
    await scopeIs("Alle Direktnachrichten");
    await userEvent.keyboard("{Control>}f{/Control}");
    await scopeIs("Diese Unterhaltung");
    await expect
      .poll(() => searches)
      .toEqual([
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
    await expect.element(page.getByRole("searchbox")).not.toBeInTheDocument();
    await openSearch();
    await expect
      .element(
        page.getByRole("searchbox", { name: "Auf diesem Server suchen" }),
      )
      .toBeVisible();
  });

  it("stays in the channel where nothing wider can be searched", async () => {
    await renderPane(null);
    await openSearch();
    await page.getByRole("searchbox").fill("snacks");
    await expect
      .element(
        page.getByRole("button", {
          name: "Zur Nachricht von Bea: here snacks",
        }),
      )
      .toBeVisible();
    expect(choice("Bereich").elements()).toHaveLength(0);
    expect(searches).toEqual(["/api/channels/c1/messages/search"]);
  });
});

describe("a member's messages (GEL-144)", () => {
  const ofServer = page.getByRole("searchbox", {
    name: "Auf diesem Server suchen",
  });
  const shown = async () => {
    await expect.element(markOf("Von Bea")).toBeVisible();
    await expect.element(ofServer).toHaveValue("");
    await expect.element(ofServer).toHaveFocus();
    await expect.element(page.getByText("4 Treffer")).toBeVisible();
    // Never limited to the channel, whatever this device remembers.
    expect(searches).toEqual(["/api/servers/s1/messages/search"]);
    expect(asked).toEqual([{ author: "p-bea", sort: "newest" }]);
    // What a blocked person wrote stays folded.
    await expect.element(page.getByText("Anzeigen")).toBeVisible();
  };

  it("opens the server's search with the channel", async () => {
    rememberSearchesWide(false);
    requestSearch("c1", "from:bea ");
    await renderPane({ in: "server", serverId: "s1" });
    await shown();
  });

  it("opens the server's search in the open channel", async () => {
    rememberSearchesWide(false);
    await renderPane({ in: "server", serverId: "s1" });
    requestSearch("c2", "from:cem ");
    requestSearch("c1", "from:bea ");
    await shown();
  });

  it("keeps the server's scope when a frame comes before the pane draws", async () => {
    rememberSearchesWide(false);
    await renderPane({ in: "server", serverId: "s1" });
    // A busy browser: the next frame is there before React has rendered.
    const frame = vi
      .spyOn(window, "requestAnimationFrame")
      .mockImplementationOnce((run) => {
        queueMicrotask(() => run(0));
        return 0;
      });
    requestSearch("c1", "from:bea ");
    await shown();
    frame.mockRestore();
  });

  it("leaves a search asked for in another channel alone", async () => {
    requestSearch("c2", "from:bea ");
    await renderPane({ in: "server", serverId: "s1" });
    await expect.element(ofServer).not.toBeInTheDocument();
    await openSearch();
    await expect.element(ofServer).toHaveValue("");
    expect(page.getByRole("button", { name: /entfernen$/ }).elements()).toEqual(
      [],
    );
  });
});

describe("search filters", () => {
  const field = page.getByRole("searchbox");
  const option = (name: string) => page.getByRole("option", { name });
  const addFilter = async (name: string) => {
    await page.getByRole("button", { name: "Filter", exact: true }).click();
    await page.getByRole("menuitem", { name }).click();
  };

  it("marks the word forms the server found, and counts", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.fill("snack");
    await expect.element(page.getByText("4 Treffer")).toBeVisible();
    await expect
      .element(hitOf(there).getByText("snacks", { exact: true }))
      .toHaveClass("lr-search-mark");
  });

  it("suggests filters and people while typing", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.click();
    await userEvent.keyboard("vo");
    await expect.element(option("Von from:")).toBeVisible();
    // A word is a word: only an arrow key takes the suggestion.
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("vo");
    await userEvent.keyboard("{ArrowDown}{Enter}");
    await expect.element(field).toHaveValue("from:");
    await userEvent.keyboard("be");
    await expect.element(option("Bea @bea")).toBeVisible();
    expect(page.getByRole("option").elements()).toHaveLength(2);
    await userEvent.keyboard("{ArrowDown}{Enter}snack");
    await expect.element(markOf("Von Ben Berg")).toBeVisible();
    await expect.element(field).toHaveValue("snack");
    // The hits of "vo" stay until the search for the finished text answers.
    await expect
      .poll(() => asked.at(-1))
      .toEqual({ sort: "newest", q: "snack", author: "p-ben" });
    await expect.element(hitOf(there)).toBeVisible();
  });

  it("searches by a filter alone and shows what the hits carry", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.fill("has:image");
    await expect
      .element(page.getByRole("img", { name: "pizza.png" }))
      .toBeInTheDocument();
    await expect
      .element(page.getByRole("link", { name: /notizen\.pdf/ }))
      .toBeVisible();
    await expect.element(page.getByText("1 Treffer")).toBeVisible();
    expect(asked).toEqual([{ sort: "newest", has: "image" }]);
  });

  it("sets and drops filters in the row above the hits", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.fill("snack");
    await addFilter("Erwähnt");
    await expect.element(field).toHaveFocus();
    await expect.element(field).toHaveValue("snack mentions:");
    await option("Cem @cem").click();
    await expect
      .poll(() => asked.at(-1))
      .toEqual({ sort: "newest", q: "snack", mentions: "p-cem" });
    await markOf("Erwähnt Cem").click();
    await expect.element(field).toHaveValue("snack ");
    await expect
      .poll(() => asked.at(-1))
      .toEqual({ sort: "newest", q: "snack" });
  });

  it("takes a day as the reader's own", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.fill("snack");
    await addFilter("Datum");
    await page.getByRole("radio", { name: "Nach" }).click();
    await expect.element(field).toHaveValue("snack after:");
    await page.getByLabelText("Tag", { exact: true }).fill("2026-03-28");
    await userEvent.keyboard("{Enter}");
    await expect.element(markOf("Nach 28.03.2026")).toBeVisible();
    await expect.element(field).toHaveValue("snack ");
    await expect
      .poll(() => asked.at(-1))
      .toEqual({
        sort: "newest",
        q: "snack",
        since: new Date(2026, 2, 29).toISOString(),
      });
    // The other end of the range is asked for next.
    await addFilter("Datum");
    await expect.element(field).toHaveValue("snack before:");
    await userEvent.keyboard("{Escape}");
    await expect
      .element(page.getByLabelText("Tag", { exact: true }))
      .not.toBeInTheDocument();
    await expect.element(field).toHaveValue("snack before:");
  });

  it("goes on from the oldest hit, and says when there are too many to count", async () => {
    await renderPane({ in: "server", serverId: "s1" });
    await openSearch();
    await field.fill("snack");
    await choose("Reihenfolge", "Älteste");
    await expect.element(page.getByText("1000+ Treffer")).toBeVisible();
    await page.getByRole("button", { name: "Neuere Treffer" }).click();
    await expect.element(hitOf(there)).toBeVisible();
    const names = page
      .getByRole("button", { name: /^Zur Nachricht von/ })
      .elements()
      .map((hit) => hit.getAttribute("aria-label"));
    expect(names).toEqual([
      expect.stringContaining("older"),
      expect.stringContaining("here"),
      expect.stringContaining("there"),
    ]);
    expect(searches.at(-1)).toBe(
      `/api/servers/s1/messages/search after ${here.created_at}|here`,
    );
  });
});
