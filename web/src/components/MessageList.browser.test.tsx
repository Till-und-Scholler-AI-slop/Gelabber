import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// No server here: nobody is blocked.
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { useSession } from "../auth/store.ts";
import type { Message } from "../messages/types.ts";
import { resetEditDrafts } from "./editDrafts.ts";
import { MentionContext } from "./mentionContext.ts";
import { MessageList } from "./MessagePane.tsx";

beforeEach(() => {
  resetEditDrafts();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

// Ada (the reader) and Bea take turns, a minute apart: every message is a
// row with its author, and Ada's have "Nachricht bearbeiten" too.
const messages: Message[] = Array.from({ length: 30 }, (_, i) => ({
  id: `m${i}`,
  channel_id: "c1",
  author:
    i % 2 === 0
      ? { id: "u1", name: "Ada", avatar_url: null }
      : { id: "u2", name: "Bea", avatar_url: null },
  content:
    i === 27 ? `Nachricht ${i}: siehe https://example.com` : `Nachricht ${i}`,
  created_at: new Date(Date.UTC(2026, 10, 27, 18, i)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: i === 28 ? [{ emoji: "👍", user_ids: ["u2"] }] : [],
  mentions: [],
  mention_everyone: false,
}));

async function renderList() {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <MentionContext.Provider
        value={{ members: [], mentionable: [], me: "u1", keywords: false }}
      >
        <button type="button">Davor</button>
        <div style={{ height: 500, display: "flex", flexDirection: "column" }}>
          <MessageList
            active
            channelId="c1"
            items={messages}
            meId="u1"
            newAfter={null}
            canModerate={false}
            canSend
            hasOlder={false}
            loadingOlder={false}
            onLoadOlder={() => {}}
            ready
            loadError={null}
            onRetry={() => {}}
            onAtLatest={() => {}}
            latestRequest={0}
            focusRequest={null}
            unreadJump={0}
            onOpened={() => {}}
            attempts={new Map()}
            fold={false}
            historyStart={<p>Anfang</p>}
          />
        </div>
        <button type="button">Danach</button>
      </MentionContext.Provider>
    </QueryClientProvider>,
  );
  const before = screen.getByRole("button", { name: "Davor" });
  const after = screen.getByRole("button", { name: "Danach" });
  const log = screen.getByRole("log", { name: "Nachrichten" });
  // The newest rows, their actions and the link are drawn.
  await expect
    .element(log.getByRole("link", { name: "https://example.com" }))
    .toBeInTheDocument();
  await expect
    .element(log.getByRole("button", { name: "Nachricht bearbeiten" }).first())
    .toBeInTheDocument();
  const message = (n: number) =>
    log.getByRole("article").filter({ hasText: `Nachricht ${n}` });
  return { screen, before, after, log, message };
}

const active = () => document.activeElement;

describe("message list keys (GEL-438)", () => {
  it("is one Tab stop, on the newest message, and Tab leaves it", async () => {
    const { before, after, log, message } = await renderList();
    before.element().focus();
    // Every press that lands in the list, on the way past it.
    let stops = 0;
    for (let presses = 0; presses < 200 && active() !== after.element();) {
      await userEvent.keyboard("{Tab}");
      presses += 1;
      if (log.element().contains(active())) stops += 1;
    }
    expect(active()).toBe(after.element());
    expect(stops).toBe(1);

    before.element().focus();
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(message(29).element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
    // Back in from below: the same message.
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(message(29).element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(before.element());
  });

  it("names the focused message by its author and time", async () => {
    const { before, message } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}");
    await expect.element(message(29)).toHaveAccessibleName(/^Bea\b.*\d/);
    await expect
      .element(message(29))
      .toHaveAccessibleDescription("Nachricht 29");
  });

  it("moves between messages with ↑ and ↓, and Tab leaves from there", async () => {
    const { before, after, message } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}");
    expect(active()).toBe(message(28).element());
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(active()).toBe(message(26).element());
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe(message(27).element());

    // The stop moved with the focus: out and back lands on it again.
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(message(27).element());
  });

  it("goes into a message's controls with → or Enter, and back with ← or Esc", async () => {
    const { before, after, message } = await renderList();
    const row = message(28);
    const chip = row.getByRole("button", { name: /^👍/ });
    const add = row.getByRole("button", { name: "Reaktion hinzufügen" });
    const reply = row.getByRole("button", { name: "Antworten" });
    const edit = row.getByRole("button", { name: "Nachricht bearbeiten" });
    const more = row.getByRole("button", { name: "Weitere Aktionen" });
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}");
    expect(active()).toBe(row.element());

    // In the order they are drawn: the reaction, then the action bar.
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(chip.element());
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(add.element());
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}");
    expect(active()).toBe(more.element());
    // The last stays the last.
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(more.element());
    await userEvent.keyboard("{ArrowLeft}");
    expect(active()).toBe(edit.element());
    await userEvent.keyboard("{ArrowLeft}");
    expect(active()).toBe(reply.element());
    await userEvent.keyboard("{Escape}");
    expect(active()).toBe(row.element());
    await userEvent.keyboard("{Enter}");
    expect(active()).toBe(chip.element());
    await userEvent.keyboard("{ArrowLeft}");
    expect(active()).toBe(row.element());

    // From a control, ↓ goes on to the next message, Tab out of the list,
    // and Shift+Tab back to that control.
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(active()).toBe(add.element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(add.element());
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe(message(29).element());
  });

  it("reaches a link in a message by the arrow keys, not by Tab", async () => {
    const { before, after, message } = await renderList();
    const link = message(27).getByRole("link", { name: "https://example.com" });
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}{ArrowUp}{ArrowRight}");
    expect(active()).toBe(link.element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
  });

  it("keeps the stop in the row after an edit opened from its button closes", async () => {
    const { before, after, message } = await renderList();
    const row = message(28);
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}{ArrowRight}{ArrowRight}");
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    const edit = row.getByRole("button", { name: "Nachricht bearbeiten" });
    expect(active()).toBe(edit.element());
    await userEvent.keyboard("{Enter}");
    const editor = page.getByRole("combobox");
    await expect.element(editor).toHaveValue("Nachricht 28");
    expect(active()).toBe(editor.element());
    await userEvent.keyboard("{Escape}");
    await expect.element(editor).not.toBeInTheDocument();
    // On the row or its edit button (GEL-401), and still the list's stop.
    const where = active();
    expect(row.element().contains(where)).toBe(true);
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(where);
  });

  it("takes Home and End to the first and the last message", async () => {
    const { before, message } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}{Home}");
    await expect.element(message(0)).toHaveFocus();
    await userEvent.keyboard("{End}");
    await expect.element(message(29)).toHaveFocus();
  });
});
