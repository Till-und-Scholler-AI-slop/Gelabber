// Jumping in a conversation (GEL-314): the real message pane against a
// server of 200 messages, of which the list loads the newest 50. A jump to
// an original that is not loaded opens its context; the context reads on
// both ways until it joins the list, and "Zurück zur vorherigen Stelle"
// returns to the row and offset the reader left.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { flushSync } from "react-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { useSession } from "../auth/store.ts";
import { saveDraft } from "../messages/drafts.ts";
import { MessageContextView } from "../messages/MessageContext.tsx";
import type { Message } from "../messages/types.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

// Tailwind does not run in these tests: what makes the panes scroll and the
// list hide under an open context.
const utilities = document.createElement("style");
utilities.textContent = `
  .relative { position: relative; }
  .absolute { position: absolute; }
  .inset-0 { inset: 0; }
  .inset-x-0 { left: 0; right: 0; }
  .flex { display: flex; }
  .flex-col { flex-direction: column; }
  .flex-1 { flex: 1 1 0%; }
  .min-h-0 { min-height: 0; }
  .overflow-y-auto { overflow-y: auto; }
  .mt-auto { margin-top: auto; }
  .w-full { width: 100%; }
  .shrink-0 { flex-shrink: 0; }
  .invisible { visibility: hidden; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
`;
document.head.append(utilities);

const COUNT = 200;
/** The newest messages the list loads. */
const LOADED = 50;
const author = (i: number) =>
  i % 2 === 0
    ? { id: "u1", name: "Ada", avatar_url: null }
    : { id: "u2", name: "Bea", avatar_url: null };
// Every fifth of the loaded messages answers one far up, which the list
// does not have; the newest answers one it has; one in the middle of the
// history answers one at its start.
const repliesTo = (i: number, count: number): number | null =>
  i === count - 1
    ? count - 30
    : i >= count - LOADED && i % 5 === 0
      ? i - (count - LOADED)
      : i === 60
        ? 5
        : null;
const message = (i: number, count: number): Message => {
  const original = repliesTo(i, count);
  return {
    id: `m${i}`,
    channel_id: "c1",
    author: author(i),
    content: `Nachricht ${i}`,
    created_at: new Date(Date.UTC(2026, 10, 27, 8, i)).toISOString(),
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    revision: 1,
    ...(original === null
      ? {}
      : {
          reply: {
            id: `m${original}`,
            deleted: false,
            author: author(original),
            excerpt: `Nachricht ${original}`,
          },
        }),
  };
};
const history = (count: number) =>
  Array.from({ length: count }, (_, i) => message(i, count));
const full = history(COUNT);
/** The server's messages, oldest first. */
let all = full;
const cursor = (m: Message) => `${m.created_at}|${m.id}`;
const indexOf = (value: string) =>
  all.findIndex((m) => m.id === value.slice(value.lastIndexOf("|") + 1));

/** The history and context reads the pane made. */
let reads: string[] = [];
/** What `GET /messages/unread` answers: the read state. */
let unread: unknown[] = [];

function answer(url: URL): unknown {
  const context = url.pathname.match(
    /^\/api\/channels\/c1\/messages\/([^/]+)\/context$/,
  );
  if (context) {
    const at = indexOf(context[1]!);
    const rows = all.slice(Math.max(0, at - 30), at + 31);
    return {
      target_id: context[1],
      messages: rows,
      before: cursor(rows[0]!),
      after: cursor(rows.at(-1)!),
    };
  }
  if (url.pathname === "/api/messages/unread") return unread;
  if (url.pathname !== "/api/channels/c1/messages") return [];
  const limit = Number(url.searchParams.get("limit") ?? LOADED);
  const before = url.searchParams.get("before");
  const after = url.searchParams.get("after");
  if (before) {
    const at = indexOf(before);
    return {
      messages: all.slice(Math.max(0, at - limit), at),
      has_more: at - limit > 0,
    };
  }
  if (after) {
    const at = indexOf(after) + 1;
    return {
      messages: all.slice(at, at + limit),
      has_more: at + limit < all.length,
    };
  }
  return { messages: all.slice(-limit), has_more: true };
}

beforeEach(() => {
  all = full;
  reads = [];
  unread = [];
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
      if (url.pathname.startsWith("/api/channels/c1/messages"))
        reads.push(`${url.pathname}${url.search}`);
      return Promise.resolve(
        new Response(JSON.stringify(answer(url)), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  // Drafts outlive the pane: a test that stops midway leaves its text in
  // the composer of the next one.
  saveDraft("u1", "c1", { text: "", files: [] });
});

async function renderPane(shown = "Nachricht 199") {
  const screen = await render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>allgemein</h1>}
          channelId="c1"
          channelName="allgemein"
          path="/servers/s1/c1"
          canSend
          canReact
        />
      </div>
    </QueryClientProvider>,
  );
  await expect.element(screen.getByText(shown)).toBeVisible();
  return screen;
}

const list = () => document.querySelector<HTMLElement>('[role="log"]')!;
const contextList = () =>
  document.querySelector<HTMLElement>(
    'section[aria-label="Nachrichtenkontext"] > .overflow-y-auto',
  );
const contextShown = () => contextList() !== null;

/** The row on top of a scroller, and its top edge below the scroller's. */
function topRow(scroller: HTMLElement, rows: string) {
  const top = scroller.getBoundingClientRect().top;
  for (const row of scroller.querySelectorAll<HTMLElement>(rows)) {
    const box = row.getBoundingClientRect();
    if (box.bottom > top)
      return { text: row.textContent, offset: box.top - top };
  }
  return null;
}
const listTop = () => topRow(list(), "[data-index]");

/** Waits until the rows stand at their measured heights, each directly below
 * the one before. Until then they stand at estimated heights, and the list
 * can still shrink by more than a scroll moved it (GEL-640). */
const rowsMeasured = () =>
  expect
    .poll(() => {
      const boxes = [...list().querySelectorAll("[data-index]")].map((row) =>
        row.getBoundingClientRect(),
      );
      return (
        boxes.length > 0 &&
        boxes.every(
          (box, i) => i === 0 || Math.abs(box.top - boxes[i - 1]!.bottom) < 1,
        )
      );
    })
    .toBe(true);

/** The reader's scroll: the wheel turns first, then the list moves. A
 * script's move alone is the layout's until its scroll event, and a list
 * that still settles at its end pins it back there before then. */
async function scrollTo(scroller: HTMLElement, top: number) {
  const before = scroller.scrollTop;
  scroller.dispatchEvent(
    new WheelEvent("wheel", { deltaY: top - before, bubbles: true }),
  );
  scroller.scrollTop = top;
  // Wait for the browser to deliver the move before sampling the virtual list.
  if (scroller.scrollTop !== before)
    await new Promise<void>((resolve) =>
      scroller.addEventListener("scroll", () => resolve(), { once: true }),
    );
}

const backPill = () =>
  page.getByRole("button", { name: "Zurück zur vorherigen Stelle" });

describe("jumping in a conversation", () => {
  it("keeps the newest search hit open when its viewport grows", async () => {
    const join = vi.fn();
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <div style={{ height: 400, display: "flex", flexDirection: "column" }}>
          <MessageContextView
            channelId="c1"
            messageId="m199"
            listed={() => true}
            onJoin={join}
            renderMessage={(row) => (
              <div style={{ height: 40 }}>{row.content}</div>
            )}
          />
        </div>
      </QueryClientProvider>,
    );
    await expect.element(screen.getByText("Nachricht 199")).toBeVisible();
    const scroller = contextList()!;
    const before = scroller.scrollTop;
    const clamped = new Promise<void>((resolve) =>
      scroller.addEventListener("scroll", () => resolve(), { once: true }),
    );
    scroller.parentElement!.parentElement!.style.height = "600px";
    await clamped;
    expect(scroller.scrollTop).toBeLessThan(before);
    expect(join).not.toHaveBeenCalled();
    scroller.scrollTop -= 100;
    await expect.poll(() => join.mock.calls.length).toBe(1);
  });

  it("keeps a scroll made just before a render, and reads on from there", async () => {
    // A render that lands between the reader's scroll and its scroll event
    // (a query settling, the pane around it) must not put the old row back.
    let render_again = () => {};
    function Context() {
      const [, setTick] = useState(0);
      render_again = () => setTick((tick) => tick + 1);
      return (
        <MessageContextView
          channelId="c1"
          messageId="m100"
          listed={() => false}
          onJoin={() => {}}
          renderMessage={(row) => (
            <div style={{ height: 40 }}>{row.content}</div>
          )}
        />
      );
    }
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <div style={{ height: 400, display: "flex", flexDirection: "column" }}>
          <Context />
        </div>
      </QueryClientProvider>,
    );
    await expect.element(screen.getByText("Nachricht 100")).toBeVisible();
    const scroller = contextList()!;
    expect(scroller.scrollTop).toBeGreaterThan(400);

    scroller.scrollTop = 0;
    flushSync(render_again);
    expect(scroller.scrollTop).toBe(0);
    await expect
      .element(screen.getByText("Nachricht 69", { exact: true }))
      .toBeInTheDocument();
    expect(reads.some((read) => read.includes("before="))).toBe(true);
  });

  it("draws a row once, not again for each page it reads (GEL-659)", async () => {
    const drawn = new Map<string, number>();
    const draw = (row: Message) => {
      drawn.set(row.id, (drawn.get(row.id) ?? 0) + 1);
      return <div style={{ height: 40 }}>{row.content}</div>;
    };
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <div style={{ height: 400, display: "flex", flexDirection: "column" }}>
          <MessageContextView
            channelId="c1"
            messageId="m100"
            renderMessage={draw}
          />
        </div>
      </QueryClientProvider>,
    );
    await expect.element(screen.getByText("Nachricht 100")).toBeVisible();
    await scrollTo(contextList()!, 0);
    await expect
      .element(screen.getByText("Nachricht 69", { exact: true }))
      .toBeInTheDocument();
    expect(drawn.size).toBe(111);
    expect([...drawn].filter(([, times]) => times > 1)).toEqual([]);

    // The next day they are drawn again: their times get a date.
    vi.useFakeTimers({
      toFake: ["Date"],
      now: Date.now() + 24 * 60 * 60 * 1000,
    });
    document.dispatchEvent(new Event("visibilitychange"));
    await expect.poll(() => drawn.get("m100")).toBe(2);
  });

  it("reads on above and below a jumped-to message until it joins the list", async () => {
    // Enough for each kind of page: around message 40 (10 to 70), the older
    // one, a full newer one (71 to 120) and the last.
    all = history(125);
    const screen = await renderPane("Nachricht 124");
    await screen
      .getByRole("button", { name: /Antwort auf Ada: Nachricht 40\./ })
      .click();
    const region = page.getByRole("region", { name: "Nachrichtenkontext" });
    await expect
      .element(
        region.getByRole("article", { name: "Gefundene Nachricht von Ada" }),
      )
      .toBeVisible();
    expect(region.getByText("Nachricht 9", { exact: true }).query()).toBeNull();

    // To the top: the page above comes in, and the row on top stays put.
    const scroller = contextList()!;
    await scrollTo(scroller, 0);
    const before = topRow(scroller, "[data-message-id]")!;
    await expect
      .element(region.getByText("Nachricht 0", { exact: true }))
      .toBeInTheDocument();
    await expect
      .poll(() => {
        const now = topRow(scroller, "[data-message-id]");
        return (
          now?.text === before.text && Math.abs(now.offset - before.offset) <= 1
        );
      })
      .toBe(true);

    // Down to the newest message: newer pages, then the list takes over.
    // Live messages do not reach the context, so nothing moves under the
    // reader on the way. The server holds the newest page until the
    // reader's scroll events have arrived: one that arrives after that page
    // joins the list at the row the reader stood on, above the newest
    // message (GEL-611).
    let newestAsked = () => {};
    const askedNewest = new Promise<void>((resolve) => (newestAsked = resolve));
    let serveNewest = () => {};
    const newest = new Promise<void>((resolve) => (serveNewest = resolve));
    const served = globalThis.fetch;
    vi.stubGlobal("fetch", async (input: RequestInfo | URL) => {
      const response = await served(input);
      const url = new URL(String(input), location.href);
      if (
        url.searchParams.has("after") &&
        !((await response.clone().json()) as { has_more: boolean }).has_more
      ) {
        newestAsked();
        await newest;
      }
      return response;
    });
    // Each step waits for what the last one brought, none for a time of its
    // own (GEL-659).
    await scrollTo(scroller, scroller.scrollHeight);
    await expect
      .element(region.getByText("Nachricht 120", { exact: true }))
      .toBeInTheDocument();
    await scrollTo(scroller, scroller.scrollHeight);
    await askedNewest;
    serveNewest();
    await expect
      .element(region.getByText("Nachricht 124", { exact: true }))
      .toBeInTheDocument();
    await scrollTo(scroller, scroller.scrollHeight);
    await expect.element(region).not.toBeInTheDocument();
    await expect.element(screen.getByText("Nachricht 124")).toBeVisible();
    // The list shows where the context stood: the reader is not taken to
    // anywhere else, and can go on reading the live list.
    expect(listTop()?.text).toMatch(/Nachricht (7[5-9]|[89]\d|1[012]\d)/);
    // There it is at the newest message, and follows it.
    await expect
      .element(
        page.getByRole("button", { name: "Zu den neuesten Nachrichten" }),
      )
      .not.toBeInTheDocument();
  });

  it("goes back to the row and offset before the jump, more than once", async () => {
    await renderPane();
    const log = list();
    // Into the history, where a reply to a message far up is in view.
    for (let round = 0; round < 2; round++) {
      await rowsMeasured();
      await scrollTo(log, log.scrollTop - 260);
      await rowsMeasured();
      const left = listTop()!;
      // A reply in view whose original the list does not have.
      const box = log.getBoundingClientRect();
      const inView = [
        ...log.querySelectorAll<HTMLElement>(".lr-reply-header"),
      ].find((button) => {
        const own = button.getBoundingClientRect();
        return (
          own.top > box.top &&
          own.bottom < box.bottom &&
          !/Nachricht 170\./.test(button.getAttribute("aria-label") ?? "")
        );
      })!;
      const reply = page.elementLocator(inView);
      await reply.click();
      await expect.poll(contextShown).toBe(true);
      await backPill().click();
      await expect.poll(contextShown).toBe(false);
      await expect
        .poll(() => {
          const now = listTop();
          return (
            now?.text === left.text && Math.abs(now.offset - left.offset) <= 2
          );
        })
        .toBe(true);
    }
    await expect.element(backPill()).not.toBeInTheDocument();
  });

  it("goes back from an original the list has, to the newest message", async () => {
    const screen = await renderPane();
    for (let round = 0; round < 2; round++) {
      await screen
        .getByRole("button", { name: /Antwort auf Ada: Nachricht 170\./ })
        .click();
      await expect
        .poll(() => listTop()?.text ?? "")
        .not.toMatch(/Nachricht 19\d/);
      await backPill().click();
      await expect.element(screen.getByText("Nachricht 199")).toBeVisible();
      await expect.element(backPill()).not.toBeInTheDocument();
    }
  });

  it("goes back through a context to the list, one jump at a time", async () => {
    const screen = await renderPane();
    await screen
      .getByRole("button", { name: /Antwort auf Ada: Nachricht 40\./ })
      .click();
    const region = page.getByRole("region", { name: "Nachrichtenkontext" });
    const scroller = await vi.waitFor(() => {
      const element = contextList();
      if (!element?.querySelector('[data-message-id="m60"]'))
        throw new Error("no context yet");
      return element;
    });
    // The answer to the message at the start, in view in the context.
    region
      .getByRole("button", { name: /Antwort auf Bea: Nachricht 5\./ })
      .element()
      .scrollIntoView({ block: "center" });
    scroller.dispatchEvent(new Event("scroll"));
    const left = topRow(scroller, "[data-message-id]")!;
    await region
      .getByRole("button", { name: /Antwort auf Bea: Nachricht 5\./ })
      .click();
    await expect
      .element(
        page
          .getByRole("region", { name: "Nachrichtenkontext" })
          .getByRole("article", { name: "Gefundene Nachricht von Bea" }),
      )
      .toBeVisible();
    // Back into the first context, at the row and offset it was left at.
    await backPill().click();
    await expect
      .poll(() => {
        const element = contextList();
        const now = element && topRow(element, "[data-message-id]");
        return (
          now?.text === left.text && Math.abs(now.offset - left.offset) <= 2
        );
      })
      .toBe(true);
    await expect
      .element(
        page.getByRole("article", { name: "Gefundene Nachricht von Ada" }),
      )
      .toBeInTheDocument();
    // And back to the newest message, where it all began.
    await backPill().click();
    await expect.poll(contextShown).toBe(false);
    await expect.element(screen.getByText("Nachricht 199")).toBeVisible();
    await expect.element(backPill()).not.toBeInTheDocument();
  });

  it("runs the messages on behind the pills (GEL-765)", async () => {
    const screen = await renderPane();
    const latest = page.getByRole("button", {
      name: "Zu den neuesten Nachrichten",
    });
    const behind = (scroller: HTMLElement) =>
      scroller.getBoundingClientRect().bottom -
      latest.element().getBoundingClientRect().bottom;
    // In the view around a message the list does not have.
    await screen
      .getByRole("button", { name: /Antwort auf Ada: Nachricht 40\./ })
      .click();
    await expect.poll(contextShown).toBe(true);
    expect(behind(contextList()!)).toBeGreaterThan(0);
    await backPill().click();
    await expect.poll(contextShown).toBe(false);
    // And in the list, away from its end.
    const log = list();
    await vi.waitFor(
      async () => {
        await scrollTo(log, log.scrollHeight - log.clientHeight - 1500);
        expect(latest.query()).not.toBeNull();
      },
      { timeout: 5000 },
    );
    expect(behind(log)).toBeGreaterThan(0);
  });

  it("keeps a message the arrow keys go to clear of the pills (GEL-765)", async () => {
    await renderPane();
    const latest = page.getByRole("button", {
      name: "Zu den neuesten Nachrichten",
    });
    const log = list();
    await vi.waitFor(
      async () => {
        await scrollTo(log, log.scrollHeight - log.clientHeight - 1500);
        expect(latest.query()).not.toBeNull();
      },
      { timeout: 5000 },
    );
    await rowsMeasured();
    const pillTop = () => latest.element().getBoundingClientRect().top;
    const bottom = (row: Element) => row.getBoundingClientRect().bottom;
    // From the last message above the pill to the ones below it.
    const from = [
      ...log.querySelectorAll<HTMLElement>(".lr-message-row"),
    ].findLast((row) => bottom(row) <= pillTop())!;
    from.focus({ preventScroll: true });
    const index = (row: Element | null) =>
      Number(row?.closest<HTMLElement>("[data-index]")?.dataset.index);
    const start = index(from);
    for (let step = 1; step <= 4; step++) {
      await userEvent.keyboard("{ArrowDown}");
      await expect.poll(() => index(document.activeElement)).toBe(start + step);
      expect(bottom(document.activeElement!)).toBeLessThanOrEqual(pillTop());
    }
  });

  it("keeps the last message clear of the pills", async () => {
    const screen = await renderPane();
    await screen
      .getByRole("button", { name: /Antwort auf Ada: Nachricht 170\./ })
      .click();
    await expect
      .poll(() => listTop()?.text ?? "")
      .not.toMatch(/Nachricht 19\d/);
    // Back at the end by hand: "Zurück" stays, over the end of the list.
    const log = list();
    await vi.waitFor(
      async () => {
        await scrollTo(log, log.scrollHeight);
        expect(
          screen.getByText("Nachricht 199").element().getBoundingClientRect()
            .bottom,
        ).toBeLessThanOrEqual(backPill().element().getBoundingClientRect().top);
      },
      { timeout: 5000 },
    );
  });
});

describe("the conversation's keys (GEL-213)", () => {
  const latestPill = () =>
    page.getByRole("button", { name: "Zu den neuesten Nachrichten" });
  /** Whether a message's row lies in the visible part of the list. */
  const inView = (text: string) => {
    const frame = list().getBoundingClientRect();
    return [...list().querySelectorAll<HTMLElement>("[data-index]")].some(
      (row) => {
        const box = row.getBoundingClientRect();
        return (
          row.textContent?.includes(text) &&
          box.bottom > frame.top &&
          box.top < frame.bottom
        );
      },
    );
  };

  it("go to the newest message with Umschalt+Bild↓ or Strg+Ende, unless the field holds text", async () => {
    await renderPane();
    const log = list();
    const composer = page.elementLocator(
      document.querySelector<HTMLTextAreaElement>(".lr-composer textarea")!,
    );
    for (const keys of [
      "{Shift>}{PageDown}{/Shift}",
      "{Control>}{End}{/Control}",
    ]) {
      // Up into the history, once the last jump has settled at the end.
      await vi.waitFor(
        async () => {
          await scrollTo(log, log.scrollHeight - log.clientHeight - 1500);
          expect(latestPill().query()).not.toBeNull();
        },
        { timeout: 5000 },
      );
      // In the composer with text the keys are the field's.
      await composer.fill("hallo");
      await userEvent.keyboard(keys);
      await expect.element(latestPill(), { timeout: 5000 }).toBeVisible();
      expect(inView("Nachricht 199")).toBe(false);
      // From the empty composer they go to the conversation.
      await composer.fill("");
      await userEvent.keyboard(keys);
      await expect
        .poll(() => inView("Nachricht 199"), { timeout: 5000 })
        .toBe(true);
      await expect
        .element(latestPill(), { timeout: 5000 })
        .not.toBeInTheDocument();
    }
  });

  it("go to the first unread message with Umschalt+Bild↑", async () => {
    unread = [
      {
        channel_id: "c1",
        server_id: "s1",
        read_message_id: "m160",
        read_at: "2026-11-27T10:40:00.000Z",
        read_order: null,
        membership_at: "2026-01-01T00:00:00.000Z",
        latest_order: null,
        unread_count: 39,
        mention_count: 0,
        suppress_everyone: false,
        content_hidden: false,
      },
    ];
    const screen = await renderPane("Nachricht 161");
    await expect
      .element(screen.getByRole("button", { name: "Springen" }))
      .toBeVisible();
    const log = list();
    // Up into the history, once the opening has settled there.
    await vi.waitFor(
      async () => {
        await scrollTo(log, Math.max(0, log.scrollTop - 1500));
        expect(inView("Nachricht 161")).toBe(false);
      },
      { timeout: 5000 },
    );
    await userEvent.keyboard("{Shift>}{PageUp}{/Shift}");
    await expect
      .poll(() => inView("Nachricht 161"), { timeout: 5000 })
      .toBe(true);
  });
});
