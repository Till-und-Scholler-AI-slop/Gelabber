// GEL-339 in the real message pane: what this device kept shows before the
// server answers and while it cannot, to read only, and the server's answer
// takes its place without moving what the reader looks at.
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { saveDraft } from "../messages/drafts.ts";
import { applyMessageCreated, showSavedCopy } from "../messages/queries.ts";
import type { Message } from "../messages/types.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

// The utility classes the layout uses: tests run without Tailwind.
const layout = `
  .flex { display: flex; }
  .flex-col { flex-direction: column; }
  .flex-1 { flex: 1 1 0%; }
  .shrink-0 { flex-shrink: 0; }
  .min-h-0 { min-height: 0; }
  .mt-auto { margin-top: auto; }
  .w-full { width: 100%; }
  .relative { position: relative; }
  .absolute { position: absolute; }
  .inset-x-0 { inset-inline: 0; }
  .overflow-y-auto { overflow-y: auto; }
`;
const message = (order: number): Message => ({
  id: `m${order}`,
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: `Nachricht ${order}.`,
  created_at: new Date(Date.UTC(2026, 10, 27, 8, order)).toISOString(),
  created_order: order,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: order,
});
const rows = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, n) => message(from + n));

let history: PromiseWithResolvers<Message[]>;
let lastRead: number;
let newest: number;
const marked: unknown[] = [];

beforeEach(() => {
  history = Promise.withResolvers();
  marked.length = 0;
  lastRead = newest = 60;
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
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), location.href);
      let body: unknown = [];
      if (pathname === "/api/channels/c1/messages")
        body = { messages: await history.promise, has_more: true };
      if (pathname === "/api/channels/c1/read") marked.push(init.body);
      if (pathname === "/api/messages/unread")
        body = [
          {
            suppress_everyone: false,
            content_hidden: false,
            channel_id: "c1",
            server_id: "s1",
            read_message_id: `m${lastRead}`,
            read_at: "2026-11-27T09:00:00.000Z",
            read_order: lastRead,
            membership_at: "2026-01-01T00:00:00.000Z",
            latest_order: newest,
            unread_count: newest - lastRead,
            mention_count: 0,
          },
        ];
      return new Response(JSON.stringify(body), {
        headers: { "Content-Type": "application/json" },
      });
    }),
  );
});

afterEach(() => {
  onlineManager.setOnline(true);
  saveDraft("u1", "c1", { text: "", files: [] });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** The pane with messages 11 to 60 kept on this device. */
async function renderPane() {
  const client = new QueryClient();
  showSavedCopy(client, { userId: "u1", generation: scopeGeneration() }, "c1", {
    messages: rows(11, 60),
    has_more: true,
  });
  await render(
    <QueryClientProvider client={client}>
      <style>{layout}</style>
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canReact
          canPin
          canModerate
        />
      </div>
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Nachricht 60.")).toBeVisible();
  return client;
}

const field = () => page.getByRole("combobox", { name: /^Nachricht an/ });
/** Scrolls up by about a screen, and waits until the list rests. */
const scrollUp = async () => {
  const rests = new Promise((resolve) =>
    list().addEventListener("scrollend", resolve, { once: true }),
  );
  await userEvent.wheel(list(), { delta: { y: -500 } });
  await rests;
};
const list = () => document.querySelector<HTMLElement>('[role="log"]')!;
const top = (order: number) =>
  Math.round(
    page
      .getByText(`Nachricht ${order}.`, { exact: true })
      .element()
      .getBoundingClientRect().top,
  );

it("shows saved messages to read only until the server answers", async () => {
  await renderPane();
  await expect
    .element(page.getByText(/^Gespeicherte Nachrichten\./))
    .toBeVisible();
  expect(field().elements()).toHaveLength(0);
  await userEvent.click(page.getByText("Nachricht 60."), { button: "right" });
  const items = page
    .getByRole("menu", { name: "Nachricht von Bea" })
    .getByRole("menuitem");
  await expect.element(items.first()).toBeVisible();
  const names = items.elements().map((item) => item.textContent);
  expect(names).toContain("Text kopieren");
  for (const refused of ["Antworten", "Anpinnen", "Löschen"])
    expect(names).not.toContain(refused);
  await userEvent.keyboard("{Escape}");
  expect(marked).toEqual([]);

  history.resolve(rows(11, 60));
  await expect.element(field()).toBeVisible();
  await expect.poll(() => marked).toHaveLength(1);
});

it("says so offline, and keeps the draft for later", async () => {
  onlineManager.setOnline(false);
  saveDraft("u1", "c1", { text: "Bis gleich", files: [] });
  await renderPane();
  await expect
    .element(page.getByText(/^Offline – gespeicherte Nachrichten\./))
    .toBeVisible();
  expect(field().elements()).toHaveLength(0);

  onlineManager.setOnline(true);
  history.resolve(rows(11, 60));
  await expect.element(field()).toHaveValue("Bis gleich");
});

it("drops deleted messages and opens at the first unread one", async () => {
  newest = 80;
  await renderPane();
  history.resolve(rows(31, 80).filter((row) => row.id !== "m59"));
  await expect.element(page.getByText("Nachricht 61.")).toBeInViewport();
  expect(
    document
      .querySelector("[data-unread-start]")
      ?.closest("[data-index]")
      ?.querySelector(".lr-message-text")?.textContent,
  ).toBe("Nachricht 61.");
  expect(page.getByText("Nachricht 59.").elements()).toHaveLength(0);
  expect(marked).toEqual([]);
});

it("leaves what a reader scrolled to where it is", async () => {
  newest = 80;
  await renderPane();
  await scrollUp();
  await expect.element(page.getByText("Nachricht 45.")).toBeInViewport();
  const before = top(45);
  history.resolve(rows(31, 80).filter((row) => row.id !== "m34"));
  await expect.element(field()).toBeVisible();
  expect(top(45)).toBe(before);
  expect(marked).toEqual([]);
});

it("opens at the unread messages when the row on screen is no longer loaded", async () => {
  lastRead = 95;
  newest = 140;
  await renderPane();
  await scrollUp();
  await expect.element(page.getByText("Nachricht 45.")).toBeInViewport();
  history.resolve(rows(91, 140));
  await expect.element(page.getByText("Nachricht 96.")).toBeInViewport();
});

it("shows no new message after a gap the saved ones leave", async () => {
  const client = await renderPane();
  applyMessageCreated(client, "u1", scopeGeneration(), "c1", message(80));
  history.resolve(rows(31, 79));
  // It came while the server was asked, so it goes under what that answers.
  await expect.element(page.getByText("Nachricht 80.")).toBeVisible();
  await expect.element(page.getByText("Nachricht 79.")).toBeVisible();
});
