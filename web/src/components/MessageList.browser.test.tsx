import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// No server here: nobody is blocked.
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));
/** How often each row was drawn, by message id. */
const drawn = new Map<string, number>();
vi.mock("./MessageRow.tsx", async (importOriginal) => {
  const { MessageRow } =
    await importOriginal<typeof import("./MessageRow.tsx")>();
  return {
    MessageRow: (props: Parameters<typeof MessageRow>[0]) => {
      const { id } = props.message;
      drawn.set(id, (drawn.get(id) ?? 0) + 1);
      return <MessageRow {...props} />;
    },
  };
});

import { InterfacePreferences } from "../interface/InterfacePreferences.tsx";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { resetQuickReactionsForTests } from "../messages/quickReactions.ts";
import type { Message } from "../messages/types.ts";
import { builtinTheme } from "../theme/presets.ts";
import { forgetThemePreview, useThemePreview } from "../theme/preview.ts";
import { ThemePreviewBar } from "../theme/ThemePreviewBar.tsx";
import { registerComposer } from "./composerFocus.ts";
import { openEdit, resetEditDrafts } from "./editDrafts.ts";
import { MentionContext } from "./mentionContext.ts";
import { MessageList } from "./MessagePane.tsx";
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";

// Tailwind does not run in these tests: the utilities that make the list
// scroll inside its 500 px and place its rows.
const utilities = document.createElement("style");
utilities.textContent = `
  .relative { position: relative; }
  .absolute { position: absolute; }
  .inset-x-0 { left: 0; right: 0; }
  .flex { display: flex; }
  .flex-col { flex-direction: column; }
  .flex-1 { flex: 1 1 0%; }
  .min-h-0 { min-height: 0; }
  .min-w-0 { min-width: 0; }
  .overflow-y-auto { overflow-y: auto; }
  .mt-auto { margin-top: auto; }
  .w-full { width: 100%; }
  .shrink-0 { flex-shrink: 0; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
`;
document.head.append(utilities);

beforeEach(() => {
  resetEditDrafts();
  resetQuickReactionsForTests();
  signIn("u1", "Ada");
});

// Ada (the reader) and Bea take turns, a minute apart: every message is a
// row with its author, and Ada's have "Nachricht bearbeiten" too.
const message = (i: number, content = `Nachricht ${i}`): Message => ({
  id: `m${i}`,
  channel_id: "c1",
  author:
    i % 2 === 0
      ? { id: "u1", name: "Ada", avatar_url: null }
      : { id: "u2", name: "Bea", avatar_url: null },
  content,
  created_at: new Date(Date.UTC(2026, 10, 27, 18, i)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: i === 28 ? [{ emoji: "👍", user_ids: ["u2"] }] : [],
  mentions: [],
  mention_everyone: false,
});
const messages: Message[] = Array.from({ length: 30 }, (_, i) =>
  message(
    i,
    i === 27 ? `Nachricht ${i}: siehe https://example.com` : `Nachricht ${i}`,
  ),
);

type FocusRequest = { id: string; n: number };
type RestoreRequest = FocusRequest & { offset: number };
/** Whether the list last said it stands at its newest row. */
const atLatest = vi.fn<(value: boolean) => void>();

function tree(
  items: Message[],
  focusRequest: FocusRequest | null = null,
  restoreRequest: RestoreRequest | null = null,
  older: { hasOlder: boolean; onLoadOlder: () => void } = {
    hasOlder: false,
    onLoadOlder: () => {},
  },
) {
  return (
    <QueryClientProvider client={queryClient}>
      <MentionContext.Provider
        value={{
          members: [],
          mentionable: [],
          roles: [],
          channels: [],
          me: "u1",
          keywords: false,
        }}
      >
        <button type="button">Davor</button>
        <div style={{ height: 500, display: "flex", flexDirection: "column" }}>
          <MessageList
            active
            channelId="c1"
            items={items}
            meId="u1"
            newAfter={null}
            canModerate={false}
            canSend
            canReact
            hasOlder={older.hasOlder}
            loadingOlder={false}
            reading={false}
            onLoadOlder={older.onLoadOlder}
            ready
            loadError={null}
            onRetry={() => {}}
            onAtLatest={atLatest}
            latestRequest={0}
            focusRequest={focusRequest}
            restoreRequest={restoreRequest}
            unreadJump={0}
            onOpened={() => {}}
            attempts={new Map()}
            fold={false}
            historyStart={<p>Anfang</p>}
          />
        </div>
        <button type="button">Danach</button>
      </MentionContext.Provider>
    </QueryClientProvider>
  );
}

let queryClient = new QueryClient();

/** Whether each drawn row starts where the one above it ends: the list
 * placed them by their measured heights. */
function stacked(list: Element) {
  const rows = [...list.querySelectorAll("[data-index]")].map((row) =>
    row.getBoundingClientRect(),
  );
  return rows.every(
    (row, i) => i === 0 || Math.abs(row.top - rows[i - 1]!.bottom) < 1,
  );
}

async function renderList(items = messages) {
  queryClient = new QueryClient();
  const screen = await render(tree(items));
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
  // And laid out: rows drawn while the list pins itself to its end are
  // measured a frame later. Until then they stand at their estimated
  // heights, and a scroll that draws more rows can shrink the list under
  // it (GEL-602).
  await expect.poll(() => stacked(log.element())).toBe(true);
  const message = (n: number) =>
    log
      .getByRole("article")
      .filter({ hasText: new RegExp(`Nachricht ${n}(?!\\d)`) });
  const rerender = (
    next: Message[],
    focusRequest?: FocusRequest | null,
    restoreRequest?: RestoreRequest,
  ) => screen.rerender(tree(next, focusRequest, restoreRequest));
  return { screen, before, after, log, message, rerender };
}

const active = () => document.activeElement;

/** Where the presses of Tab, from `before` to `after`, land in the list. */
async function tabStops(before: Element, after: Element, log: Element) {
  (before as HTMLElement).focus();
  const stops: Element[] = [];
  for (let presses = 0; presses < 200 && active() !== after;) {
    await userEvent.keyboard("{Tab}");
    presses += 1;
    const now = active();
    if (now && log.contains(now)) stops.push(now);
  }
  expect(active()).toBe(after);
  return stops;
}

/** How far the list stands above its end. */
const gap = (list: Element) =>
  list.scrollHeight - list.scrollTop - list.clientHeight;

describe("message list keys (GEL-438)", () => {
  it("is one Tab stop: the newest message, then its controls (GEL-104)", async () => {
    const { before, after, log, message } = await renderList();
    const row = message(29);
    const inRow = [
      row.element(),
      ...row.getByRole("button").elements(),
    ] as Element[];
    // Every press that lands in the list, on the way past it: no other
    // message's controls.
    expect(
      await tabStops(before.element(), after.element(), log.element()),
    ).toEqual(inRow);

    // Back in from below where the focus was last, and up to the message.
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(inRow.at(-1));
    await userEvent.keyboard("{Escape}");
    expect(active()).toBe(row.element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(before.element());
    // Outside the list one element of it is left to Tab to.
    expect(log.element().querySelectorAll('[tabindex="0"]')).toHaveLength(1);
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

  it("cuts a long message's spoken text after 200 characters", async () => {
    const long = [...messages];
    long[29] = message(29, `Nachricht 29 **${"a".repeat(300)}**`);
    const { message: row } = await renderList(long);
    await expect
      .element(row(29))
      .toHaveAccessibleDescription(`Nachricht 29 ${"a".repeat(187)}…`);
  });

  it("moves between messages with ↑ and ↓, and comes back to the same one", async () => {
    const { before, message } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}");
    expect(active()).toBe(message(28).element());
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(active()).toBe(message(26).element());
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe(message(27).element());

    // The stop moved with the focus: out and back lands on it again.
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(before.element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(message(27).element());
  });

  it("moves by the messages in view with Page Up and Page Down (GEL-104)", async () => {
    const { before, log, message: row } = await renderList();
    const list = log.element();
    const inView = () => {
      const view = list.getBoundingClientRect();
      return [...list.querySelectorAll<HTMLElement>("[data-index]")].filter(
        (box) => {
          const rect = box.getBoundingClientRect();
          return rect.top >= view.top - 1 && rect.bottom <= view.bottom + 1;
        },
      ).length;
    };
    before.element().focus();
    await userEvent.keyboard("{Tab}");
    const up = 29 - inView();
    await userEvent.keyboard("{PageUp}");
    await expect.element(row(up)).toHaveFocus();
    await expect.element(row(up)).toBeInViewport();
    // Up to the oldest message, and down to the newest again.
    for (let n = 0; n < 30; n += 1) await userEvent.keyboard("{PageUp}");
    await expect.element(row(0)).toHaveFocus();
    for (let n = 0; n < 30; n += 1) await userEvent.keyboard("{PageDown}");
    await expect.element(row(29)).toHaveFocus();
    expect(gap(list)).toBeLessThanOrEqual(1);
  });

  it("loads older messages past the top, and keeps the focus where it was", async () => {
    const onLoadOlder = vi.fn();
    const { before, message: row, screen } = await renderList();
    const older = { hasOlder: true, onLoadOlder };
    await screen.rerender(tree(messages, null, null, older));
    before.element().focus();
    await userEvent.keyboard("{Tab}");
    expect(onLoadOlder).not.toHaveBeenCalled();
    for (let n = 28; n >= 0; n -= 1) await userEvent.keyboard("{ArrowUp}");
    await userEvent.keyboard("{ArrowUp}");
    await expect.poll(() => onLoadOlder).toHaveBeenCalled();
    const focused = active();
    expect(focused).toBe(row(0).element());
    const page = Array.from({ length: 20 }, (_, i) => ({
      ...message(0, `Älter ${i}`),
      id: `o${i}`,
    }));
    await screen.rerender(tree([...page, ...messages], null, null, older));
    await expect.element(screen.getByText("Älter 19")).toBeInTheDocument();
    expect(active()).toBe(focused);
    await userEvent.keyboard("{ArrowUp}");
    await expect
      .element(screen.getByRole("article").filter({ hasText: "Älter 19" }))
      .toHaveFocus();
  });

  it("goes into a message's controls with → or Enter, and back with ← or Esc", async () => {
    const { before, after, message } = await renderList();
    const row = message(28);
    const chip = row.getByRole("button", { name: /^👍/ });
    const quick = row.getByRole("button", { name: "Mit 👍 reagieren" });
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
    expect(active()).toBe(quick.element());
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}");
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

    // Tab goes the same way (GEL-104), and from the last one out of the
    // list; Shift+Tab comes back to it. ↓ goes on to the next message.
    await userEvent.keyboard("{Tab}{Tab}");
    expect(active()).toBe(quick.element());
    await userEvent.keyboard("{Shift>}{Tab}{Tab}{/Shift}");
    expect(active()).toBe(row.element());
    await userEvent.keyboard("{Tab}{Tab}{Tab}{Tab}{Tab}{Tab}{Tab}{Tab}");
    expect(active()).toBe(more.element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(active()).toBe(more.element());
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe(message(29).element());
  });

  it("reaches a link in a message by the arrow keys and by Tab", async () => {
    const { before, message } = await renderList();
    const link = message(27).getByRole("link", { name: "https://example.com" });
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}{ArrowUp}{ArrowRight}");
    expect(active()).toBe(link.element());
    await userEvent.keyboard("{Escape}{Tab}");
    expect(active()).toBe(link.element());
  });

  it("keeps the stop in the row after an edit opened from its button closes", async () => {
    const { before, after, log, message } = await renderList();
    const row = message(28);
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}{ArrowRight}{ArrowRight}");
    await userEvent.keyboard(
      "{ArrowRight}{ArrowRight}{ArrowRight}{ArrowRight}{ArrowRight}",
    );
    const edit = row.getByRole("button", { name: "Nachricht bearbeiten" });
    expect(active()).toBe(edit.element());
    await userEvent.keyboard("{Enter}");
    const editor = page.getByRole("combobox");
    await expect.element(editor).toHaveValue("Nachricht 28");
    expect(active()).toBe(editor.element());
    await userEvent.keyboard("{Escape}");
    await expect.element(editor).not.toBeInTheDocument();
    // On the row or its edit button (GEL-401), and still the list's stop.
    const where = active() as HTMLElement;
    expect(row.element().contains(where)).toBe(true);
    after.element().focus();
    await expect
      .poll(() => [...log.element().querySelectorAll('[tabindex="0"]')])
      .toEqual([where]);
  });

  it("takes Home and End to the first and the last message", async () => {
    const { before, log, message } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}{Home}");
    await expect.element(message(0)).toHaveFocus();
    // At once, before an animated scroll to the top could have ended: it
    // would carry the list, and the message End focused, away again.
    await userEvent.keyboard("{End}");
    await expect.element(message(29)).toHaveFocus();
    expect(gap(log.element())).toBeLessThanOrEqual(1);
    await userEvent.keyboard("{Home}{End}{Home}");
    await expect.element(message(0)).toHaveFocus();
    expect(log.element().scrollTop).toBe(0);
  });

  it("keeps a wide code block out of the Tab order of other messages", async () => {
    // Wider than the list: the block scrolls sideways, and Chromium puts
    // a scroller without focusable content in the Tab order by itself.
    const wide = [...messages];
    wide[26] = message(26, "Nachricht 26\n```\n" + "x".repeat(600) + "\n```");
    const { before, after, log, message: row } = await renderList(wide);
    const block = row(26).element().querySelector("pre")!;
    expect(block.scrollWidth).toBeGreaterThan(block.clientWidth);
    expect(
      await tabStops(before.element(), after.element(), log.element()),
    ).not.toContain(block);

    row(26).element().focus();
    // Its copy button, then the block, which scrolls with ← and →.
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(active()).toBe(block);
    await userEvent.keyboard("{Escape}{Tab}{Tab}");
    expect(active()).toBe(block);
  });

  it("keeps a code block out of the Tab order that scrolls only after a resize", async () => {
    const narrow = [...messages];
    narrow[26] = message(26, "Nachricht 26\n```\n" + "x".repeat(60) + "\n```");
    const { before, after, log, message: row } = await renderList(narrow);
    const block = row(26).element().querySelector("pre")!;
    expect(block.scrollWidth).toBeLessThanOrEqual(block.clientWidth);
    // Narrower (a smaller window) by a bit that changes no row's height:
    // the rows stay as they are, and no row is drawn or removed.
    block.parentElement!.style.width = "200px";
    await expect.poll(() => block.scrollWidth > block.clientWidth).toBe(true);
    expect(
      await tabStops(before.element(), after.element(), log.element()),
    ).not.toContain(block);
  });

  it("keeps following new messages after ↑ and ↓ only moved the focus", async () => {
    const { before, log, message: row, rerender } = await renderList();
    const list = log.element();
    expect(gap(list)).toBeLessThanOrEqual(1);
    before.element().focus();
    // Within the rows in view: the list does not move.
    await userEvent.keyboard("{Tab}{ArrowUp}{ArrowUp}{ArrowDown}{ArrowDown}");
    expect(active()).toBe(row(29).element());
    expect(gap(list)).toBeLessThanOrEqual(1);
    await rerender([...messages, message(30)]);
    await expect.element(row(30)).toBeInTheDocument();
    await expect.poll(() => gap(list)).toBeLessThanOrEqual(1);
    expect(active()).toBe(row(29).element());
  });

  it("stays in the history when ↑ scrolled the list up", async () => {
    const { before, log, message: row, rerender } = await renderList();
    const list = log.element();
    before.element().focus();
    await userEvent.keyboard("{Tab}");
    for (let n = 28; n >= 10; n -= 1) await userEvent.keyboard("{ArrowUp}");
    expect(active()).toBe(row(10).element());
    const top = list.scrollTop;
    expect(gap(list)).toBeGreaterThan(100);
    const height = list.scrollHeight;
    await rerender([...messages, message(30)]);
    await expect.poll(() => list.scrollHeight).toBeGreaterThan(height);
    expect(list.scrollTop).toBe(top);
    expect(active()).toBe(row(10).element());
  });

  it("keeps focus in the list when the focused message is deleted", async () => {
    const { before, log, message: row, rerender } = await renderList();
    before.element().focus();
    await userEvent.keyboard("{Tab}{ArrowUp}");
    expect(active()).toBe(row(28).element());
    await rerender(messages.filter((entry) => entry.id !== "m28"));
    await expect.element(row(28)).not.toBeInTheDocument();
    await expect.poll(() => log.element().contains(active())).toBe(true);
    // The message now in its place, and only it and its controls are in the
    // Tab order.
    expect(active()).toBe(row(29).element());
    for (const stop of log.element().querySelectorAll('[tabindex="0"]'))
      expect(active()!.contains(stop)).toBe(true);
  });

  it("moves the stop to a new message while focus has not been in the list", async () => {
    const { before, after, log, message: row, rerender } = await renderList();
    await expect.element(row(29)).toHaveAttribute("tabindex", "0");
    await rerender([...messages, message(30)]);
    await expect.element(row(30)).toHaveAttribute("tabindex", "0");
    expect(log.element().querySelectorAll('[tabindex="0"]')).toHaveLength(1);
    const stops = await tabStops(
      before.element(),
      after.element(),
      log.element(),
    );
    expect(stops[0]).toBe(row(30).element());
  });

  it("takes Esc on a control back to its message, then to the composer", async () => {
    // The page marks the conversation read on an Esc no one else took
    // (MessagePane): a prevented one.
    const pageGot: boolean[] = [];
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") pageGot.push(!event.defaultPrevented);
    };
    window.addEventListener("keydown", onKey);
    try {
      const { before, message: row } = await renderList();
      before.element().focus();
      await userEvent.keyboard("{Tab}{ArrowUp}{ArrowRight}");
      expect(active()).not.toBe(row(28).element());
      await userEvent.keyboard("{Escape}");
      expect(active()).toBe(row(28).element());
      // Where nobody can write, Esc on the message is the page's.
      await userEvent.keyboard("{Escape}");
      expect(pageGot).toEqual([false, true]);

      const composer = document.createElement("textarea");
      document.body.append(composer);
      const unregister = registerComposer(composer, () => {});
      onTestFinished(() => {
        unregister();
        composer.remove();
      });
      await userEvent.keyboard("{Escape}");
      expect(active()).toBe(composer);
      expect(pageGot).toEqual([false, true, false]);
    } finally {
      window.removeEventListener("keydown", onKey);
    }
  });
});

// What ↑ in the empty composer does, once it opened the edit in the store.
describe("an edit opened from outside the list (GEL-188)", () => {
  const editor = () => page.getByRole("combobox");

  async function renderEdit() {
    const list = await renderList();
    expect(list.message(2).query()).toBeNull();
    openEdit("c1", "m2", "Nachricht 2");
    await list.rerender(messages, { id: "m2", n: 1 });
    await expect.element(editor()).toHaveValue("Nachricht 2");
    await expect.element(editor()).toHaveFocus();
    return list;
  }

  it("puts the focus on the row when that edit closes", async () => {
    const { message: row } = await renderEdit();
    await userEvent.keyboard("{Escape}");
    await expect.element(editor()).not.toBeInTheDocument();
    expect(active()).toBe(row(2).element());
  });

  it("keeps the list at its end when the newest row gets its editor", async () => {
    const newest = messages.slice(0, 29);
    const list = await renderList(newest);
    const log = list.log.element();
    await expect.poll(() => atLatest.mock.lastCall).toEqual([true]);
    openEdit("c1", "m28", "Nachricht 28");
    await list.rerender(newest, { id: "m28", n: 1 });
    await expect.element(editor()).toHaveFocus();
    // The row grew by its editor; the end of the list is still its end.
    await expect
      .element(page.getByRole("button", { name: "Speichern" }))
      .toBeVisible();
    await expect.poll(() => gap(log)).toBeLessThanOrEqual(1);
    // "Zu den neuesten Nachrichten" is shown while this is false.
    expect(atLatest.mock.lastCall).toEqual([true]);
  });

  it("gives the keyboard back to an editor that is already drawn", async () => {
    const { before } = await renderEdit();
    await userEvent.keyboard(" neu");
    before.element().focus();
    openEdit("c1", "m2", "Nachricht 2");
    await expect.element(editor()).toHaveFocus();
    await expect.element(editor()).toHaveValue("Nachricht 2 neu");
  });
});

// Back to where the reader was, or where a message's context handed over
// to the list (GEL-314).
describe("a place shown again", () => {
  /** How far below the top of the list a message's row starts. */
  const rowOffset = (log: Element, article: Element) =>
    article.closest("[data-index]")!.getBoundingClientRect().top -
    log.getBoundingClientRect().top;

  it("shows the row as far from the top as it was", async () => {
    const { log, message: row, rerender } = await renderList();
    await rerender(messages, null, { id: "m10", offset: 40, n: 1 });
    await expect.element(row(10)).toBeInTheDocument();
    await expect
      .poll(() => Math.round(rowOffset(log.element(), row(10).element())))
      .toBe(40);
    expect(atLatest.mock.lastCall).toEqual([false]);
  });

  it("stands there when the rows below turn out taller than estimated", async () => {
    // Texts of nine lines at the end, which the list never drew.
    const items = messages.map((item, i) =>
      i > 25 ? message(i, `Nachricht ${i}${"\nZeile".repeat(8)}`) : item,
    );
    queryClient = new QueryClient();
    const screen = await render(tree(items.slice(0, 5)));
    const log = screen.getByRole("log", { name: "Nachrichten" });
    const list = log.element() as HTMLElement;
    const row = (n: number) => list.querySelector(`[data-index="${n}"]`);
    await expect.poll(() => row(4)).not.toBeNull();
    atLatest.mockClear();
    await screen.rerender(tree(items, null, { id: "m25", offset: 20, n: 1 }));
    await expect.poll(() => row(29)).not.toBeNull();
    await expect.poll(() => stacked(list)).toBe(true);
    expect(rowOffset(list, row(25)!)).toBeCloseTo(20, 0);
    expect(gap(list)).toBeGreaterThan(16);
    expect(atLatest).not.toHaveBeenCalledWith(true);
  });

  it("is at the newest message when the list cannot scroll down that far", async () => {
    const { log, rerender } = await renderList();
    const list = log.element() as HTMLElement;
    await expect.poll(() => atLatest.mock.lastCall).toEqual([true]);
    list.scrollTop -= 300;
    list.dispatchEvent(new Event("scroll"));
    await expect.poll(() => atLatest.mock.lastCall).toEqual([false]);
    // The newest row at the top: below it is less than a screen.
    await rerender(messages, null, { id: "m29", offset: 0, n: 1 });
    await expect.poll(() => atLatest.mock.lastCall).toEqual([true]);
    expect(gap(list)).toBeLessThanOrEqual(1);
  });
});

describe("drawing the rows (GEL-659)", () => {
  afterEach(() => void vi.useRealTimers());

  const list = () => document.querySelector<HTMLElement>('[role="log"]')!;
  const shown = () =>
    [...list().querySelectorAll<HTMLElement>("[data-index]")].map(
      (row) => `m${row.dataset.index}`,
    );

  it("leaves the rows in view alone while the list scrolls", async () => {
    const { screen } = await renderList();
    const before = shown();
    const counts = new Map(drawn);
    const above = `Nachricht ${Number(before[0]!.slice(1)) - 1}`;
    list().dispatchEvent(new WheelEvent("wheel", { deltaY: -300 }));
    list().scrollTop -= 300;
    // The list has rendered: it has a row it did not have.
    await expect
      .element(screen.getByText(above, { exact: true }))
      .toBeInTheDocument();
    const still = shown().filter((id) => before.includes(id));
    expect(still.length).toBeGreaterThan(5);
    expect(still.filter((id) => drawn.get(id) !== counts.get(id))).toEqual([]);
  });

  it("dates the rows once their day is over", async () => {
    const sent = new Date(messages[29]!.created_at).getTime();
    vi.useFakeTimers({ toFake: ["Date"], now: sent });
    const screen = await render(tree(messages));
    const row = screen.getByRole("article", { name: /Bea/ }).last();
    await expect.element(row).toBeVisible();
    const time = () => row.element().querySelector("time")!.textContent;
    expect(time()).toMatch(/^\d\d:\d\d$/);
    vi.setSystemTime(sent + 24 * 60 * 60 * 1000);
    document.dispatchEvent(new Event("visibilitychange"));
    await expect.poll(time).toMatch(/^\d\d\.\d\d\., \d\d:\d\d$/);
  });
});

describe("the message display and text size (GEL-240)", () => {
  const { patch } = useInterfacePreferences.getState();
  afterEach(() => {
    patch({ messageDisplay: "cozy", messageScale: "100" });
    document.documentElement.removeAttribute("style");
  });

  const code = "Mit `Code` und mehr";
  // Bea twice within a minute, then Ada with a quote, a file and a reaction.
  const talk: Message[] = [
    message(1, "Bin gleich da"),
    { ...message(1, "Noch fünf Minuten"), id: "m1b" },
    {
      ...message(2, code),
      reply: {
        id: "m1",
        author: { id: "u2", name: "Bea" },
        excerpt: "Bin gleich da",
        deleted: false,
      } as Message["reply"],
      attachments: [
        {
          id: "a1",
          filename: "plan.pdf",
          content_type: "application/pdf",
          size: 1000,
        },
      ],
      reactions: [{ emoji: "👍", user_ids: ["u2"] }],
    },
  ];
  async function renderTalk() {
    queryClient = new QueryClient();
    const screen = await render(
      <>
        <InterfacePreferences />
        {tree(talk)}
      </>,
    );
    const row = (text: string) =>
      screen
        .getByRole("article")
        .filter({ has: page.getByText(text, { exact: true }) });
    await expect.element(row("Bin gleich da").first()).toBeVisible();
    return { screen, row };
  }
  const box = (element: Element | null) => element!.getBoundingClientRect();
  const size = (element: Element | null) =>
    parseFloat(getComputedStyle(element!).fontSize);

  it("puts time, name and text on one line, without the avatar", async () => {
    const { row } = await renderTalk();
    const first = row("Bin gleich da").first().element();
    const part = (selector: string) => first.querySelector(selector);
    const cozy = first.getBoundingClientRect().height;
    expect(box(part(".lr-message-text")).top).toBeGreaterThanOrEqual(
      box(part(".lr-message-author")).bottom - 1,
    );

    patch({ messageDisplay: "compact" });
    await expect
      .poll(() => first.getBoundingClientRect().height)
      .toBeLessThan(cozy / 1.5);
    const time = box(part("time"));
    const name = box(part(".lr-message-author"));
    const text = box(part(".lr-message-text"));
    expect(time.right).toBeLessThan(name.left);
    expect(name.right).toBeLessThan(text.left);
    for (const at of [time, name]) {
      const middle = at.top + at.height / 2;
      expect(middle).toBeGreaterThan(text.top);
      expect(middle).toBeLessThan(text.bottom);
    }
    expect(getComputedStyle(part(".lr-message-avatar")!).visibility).toBe(
      "hidden",
    );
    // The time of day, which the day line above the row gives its date.
    expect(part("time")!.getAttribute("data-clock")).toMatch(/^\d\d:\d\d$/);
  });

  it("shows a continued message's time once the message has the focus", async () => {
    patch({ messageDisplay: "compact" });
    const { row } = await renderTalk();
    const second = row("Noch fünf Minuten").element() as HTMLElement;
    const time = second.querySelector("time")!;
    expect(getComputedStyle(time).visibility).toBe("hidden");
    second.focus();
    expect(getComputedStyle(time).visibility).toBe("visible");
  });

  it("keeps the quote, the file and the reaction, around the line", async () => {
    patch({ messageDisplay: "compact" });
    const { screen } = await renderTalk();
    const last = screen.getByRole("article").last();
    const quote = last.getByRole("button", { name: /Bea/ }).first();
    const file = last.getByText("plan.pdf");
    // The first: the bar over the row offers the same emoji.
    const reaction = last.getByRole("button", { name: /👍/ }).first();
    for (const part of [quote, file, reaction])
      await expect.element(part).toBeVisible();
    // Measured at once: the list moves the row while it learns the heights.
    const [above, line, ...below] = [
      quote.element(),
      last.element().querySelector(".lr-message-text"),
      file.element(),
      reaction.element(),
    ].map(box);
    expect(above.bottom).toBeLessThanOrEqual(line.top + 2);
    for (const { top } of below)
      expect(top).toBeGreaterThanOrEqual(line.bottom - 1);
  });

  it("reads the same to a screen reader", async () => {
    const { screen } = await renderTalk();
    const list = screen.getByRole("log").element();
    const names = () =>
      [...list.querySelectorAll("[role=article]")].map((article) =>
        article
          .getAttribute("aria-labelledby")!
          .split(" ")
          .map((id) => document.getElementById(id)!.textContent),
      );
    const cozy = { names: names(), text: list.textContent };
    patch({ messageDisplay: "compact" });
    await expect
      .poll(() => list.getAttribute("data-message-display"))
      .toBe("compact");
    expect({ names: names(), text: list.textContent }).toEqual(cozy);
    // Still there for a screen reader: neither hidden nor taken out.
    const time = list.querySelector(".lr-message-time")!;
    expect(time.checkVisibility({ visibilityProperty: true })).toBe(true);
  });

  it("scales the text, code and quotes of messages alone", async () => {
    const { screen } = await renderTalk();
    const last = screen.getByRole("article").last().element();
    const text = last.querySelector(".lr-message-text");
    const inline = last.querySelector(".lr-md-code");
    const around = [".lr-message-author", ".lr-reply-header", ".lr-reaction"];
    const sizes = () => around.map((one) => size(last.querySelector(one)));
    const before = sizes();
    expect(size(text)).toBe(14.5);
    const codeSize = size(inline);
    patch({ messageScale: "125" });
    await expect.poll(() => size(text)).toBeCloseTo(14.5 * 1.25, 2);
    expect(size(inline)).toBeCloseTo(codeSize * 1.25, 2);
    expect(sizes()).toEqual(before);
    patch({ messageScale: "87.5" });
    await expect.poll(() => size(text)).toBeCloseTo(14.5 * 0.875, 2);
  });

  it.each([
    { messageDisplay: "compact" } as const,
    { messageScale: "125" } as const,
  ])("keeps the row on top in place when %o is chosen", async (choice) => {
    queryClient = new QueryClient();
    const long = messages.map((one, i) => ({
      ...one,
      content: `${one.content} ${"und so weiter ".repeat((i % 4) * 12)}`,
    }));
    const screen = await render(
      <>
        <InterfacePreferences />
        {tree(long)}
      </>,
    );
    const list = screen.getByRole("log").element() as HTMLElement;
    await expect.poll(() => stacked(list)).toBe(true);
    list.dispatchEvent(new WheelEvent("wheel", { deltaY: -700 }));
    list.scrollTop -= 700;
    list.dispatchEvent(new Event("scroll"));
    await expect.poll(() => stacked(list)).toBe(true);
    const listTop = box(list).top;
    // The rows begin below the line that says older ones load.
    const above =
      list.querySelector<HTMLElement>("[data-index]")!.parentElement!.offsetTop;
    const top = [...list.querySelectorAll("[data-index]")].find(
      (one) => box(one).bottom > listTop + above + 1,
    )!;
    const index = top.getAttribute("data-index");
    const at = () => {
      const now = list.querySelector(`[data-index="${index}"]`);
      return now && box(now).top - listTop;
    };
    const before = at()!;
    const height = list.scrollHeight;
    patch(choice);
    await expect.poll(() => list.scrollHeight).not.toBe(height);
    await expect.poll(() => stacked(list)).toBe(true);
    await expect.poll(() => Math.abs(at()! - before)).toBeLessThanOrEqual(1);
  });
});

// GEL-224: the list's own Esc goes from a control to its message and on to
// the composer.
it("ends a theme tried on with the first Esc, from the card's button", async () => {
  onTestFinished(() => {
    forgetThemePreview();
    vi.unstubAllGlobals();
  });
  vi.stubGlobal("fetch", async () =>
    Promise.resolve(new Response(JSON.stringify(builtinTheme("nord")))),
  );
  const card = {
    id: "nord",
    filename: "Nord.gelabber-theme.json",
    content_type: "application/json",
    size: 400,
  };
  await render(
    <>
      <ThemePreviewBar />
      {tree([message(0), { ...message(1), attachments: [card] }])}
    </>,
  );
  const tried = () => useThemePreview.getState().preview !== null;
  const button = page.getByRole("button", { name: "Vorschau" });
  await button.click();
  await expect.element(button).toHaveFocus();
  expect(tried()).toBe(true);
  await userEvent.keyboard("{Escape}");
  expect(tried()).toBe(false);
  // The next one is the list's again.
  await expect.element(button).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect
    .element(page.getByRole("article").filter({ hasText: "Nachricht 1" }))
    .toHaveFocus();

  // A menu opened over the list has the key first.
  await button.click();
  await page.getByRole("button", { name: "Weitere Aktionen" }).last().click();
  await expect.element(page.getByRole("menu")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("menu")).not.toBeInTheDocument();
  expect(tried()).toBe(true);
  await userEvent.keyboard("{Escape}");
  expect(tried()).toBe(false);
});
