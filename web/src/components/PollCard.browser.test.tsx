// Polls and the line at their end in the message list (GEL-90).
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

const sent = vi.hoisted(() => ({
  api: vi.fn<(path: string, init?: { method?: string }) => Promise<unknown>>(),
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { ApiError } from "../api/client.ts";
import { useMessages } from "../messages/queries.ts";
import type { Message, Poll } from "../messages/types.ts";
import { useConfirm } from "./confirm.ts";
import { JumpTo } from "./messagePaneContext.ts";
import { MessageRow } from "./MessageRow.tsx";
import { clearToasts, useToasts } from "./toasts.ts";
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";

const HOUR = 3_600_000;
const QUESTION = "**Pizza** oder <@u1> :pizza: https://a.example?";

const poll = (
  votes: number[],
  voters: number,
  patch: Partial<Poll> = {},
): Poll => ({
  answers: votes.map((count, index) => ({
    text: ["Ja", "Nein", "*Egal*"][index]!,
    votes: count,
  })),
  multiple: false,
  voters,
  ends_at: new Date(Date.now() + 3 * HOUR - 1_000).toISOString(),
  ended_at: null,
  mine: [],
  ...patch,
});

const message = (patch: Partial<Message>): Message => ({
  id: "m1",
  revision: 1,
  channel_id: "c1",
  author: { id: "u2", name: "Bob", avatar_url: null },
  content: QUESTION,
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  ...patch,
});

/** What the server has, and how it answers everything but the list. */
let stored: Message;
let answer: (path: string, method: string) => unknown;
const jumpTo = vi.fn();

type Rights = { canReact?: boolean; canModerate?: boolean; mine?: boolean };

function Row({ canReact = true, canModerate = false, mine = false }: Rights) {
  const { data } = useMessages("c1", true);
  const shown = data?.pages[0]?.messages[0];
  return shown ? (
    <MessageRow
      message={shown}
      continued={false}
      mine={mine}
      canSend
      canReact={canReact}
      canDelete={mine || canModerate}
      canModerate={canModerate}
      onEdit={() => {}}
      onDelete={() => {}}
    />
  ) : null;
}

async function show(shown: Message, rights: Rights = {}) {
  stored = shown;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const screen = await render(
    <QueryClientProvider client={client}>
      <JumpTo.Provider value={jumpTo}>
        <Row {...rights} />
      </JumpTo.Provider>
    </QueryClientProvider>,
  );
  await expect.element(page.getByRole("article")).toBeVisible();
  return screen;
}

const answerButton = (name: RegExp) => page.getByRole("button", { name });
/** The text of the message, on one line. */
const shownText = () => {
  const text = page.getByRole("article").element().textContent ?? "";
  return text.replace(/\u00a0/g, " ");
};
/** Every answer as a screen reader hears it: pressed or not, and its name. */
const answers = () =>
  page
    .getByRole("listitem")
    .elements()
    .map((item) => {
      const button = item.querySelector("button")!;
      const pressed = button.getAttribute("aria-pressed") === "true";
      return `${pressed ? "[x] " : ""}${button.getAttribute("aria-label")}`.replace(
        /\u00a0/g,
        " ",
      );
    });
const calls = () =>
  sent.api.mock.calls
    .filter(([, init]) => init?.method)
    .map(([path, init]) => `${init!.method} ${path}`);

beforeEach(() => {
  jumpTo.mockReset();
  clearToasts();
  answer = () => {
    throw new Error("unexpected request");
  };
  sent.api.mockReset();
  sent.api.mockImplementation(async (path, init) =>
    path.startsWith("/channels/c1/messages")
      ? { messages: [stored], has_more: false }
      : answer(path, init?.method ?? "GET"),
  );
  signIn("u1", "Ada");
});
afterEach(() => useConfirm.setState({ pending: null }));

describe("a poll", () => {
  it("shows the question and the answers as plain text, with votes, shares and the time left", async () => {
    await show(message({ poll: poll([1, 3, 0], 4, { mine: [1] }) }), {
      mine: true,
    });
    const row = page.getByRole("article");
    await expect.element(page.getByText(QUESTION)).toBeVisible();
    await expect.element(row).toHaveAccessibleDescription(QUESTION);
    expect(row.element().querySelector("a")).toBeNull();
    expect(answers()).toEqual([
      "Ja, 1 Stimme, 25 %",
      "[x] Nein, 3 Stimmen, 75 %",
      "*Egal*, 0 Stimmen, 0 %",
    ]);
    expect(shownText()).toContain(
      "Noch 3 Stunden, 4 Personen haben abgestimmt",
    );
    // It is mine, but nothing of it can be edited.
    await userEvent.click(row, { button: "right", position: { x: 4, y: 4 } });
    const menu = page.getByRole("menu");
    await expect
      .element(menu.getByRole("menuitem", { name: "Antworten" }))
      .toBeVisible();
    expect(
      page.getByRole("menuitem", { name: /bearbeiten/i }).query(),
    ).toBeNull();
  });

  it("draws only the bar of the own vote in the accent", async () => {
    document.documentElement.style.setProperty("--lr-accent", "rgb(255 0 0)");
    document.documentElement.style.setProperty("--lr-text", "rgb(255 255 255)");
    onTestFinished(() => document.documentElement.removeAttribute("style"));
    await show(message({ poll: poll([1, 3, 0], 4, { mine: [0] }) }));
    const [own, other] = [...document.querySelectorAll(".lr-poll-bar")].map(
      (bar) => getComputedStyle(bar).backgroundColor,
    );
    expect(own).toBe("color(srgb 1 0 0 / 0.3)");
    expect(other).toBe("color(srgb 1 1 1 / 0.12)");
  });

  it("shows once it ended who won, all of a tie, or that nobody voted", async () => {
    const ended = { ended_at: "2026-11-28T18:00:00Z" };
    const won = await show(message({ poll: poll([1, 3, 0], 4, ended) }));
    expect(answers()).toEqual([
      "Ja, 1 Stimme, 25 %",
      "Nein, 3 Stimmen, 75 %, Gewonnen",
      "*Egal*, 0 Stimmen, 0 %",
    ]);
    expect(shownText()).toContain("Beendet, 4 Personen haben abgestimmt");
    (answerButton(/^Ja/).element() as HTMLElement).click();
    expect(calls()).toEqual([]);
    await won.unmount();

    // The end has passed, and the server has not said so yet.
    const tie = await show(
      message({
        poll: poll([2, 2, 0], 4, { ends_at: "2026-11-28T18:00:00Z" }),
      }),
      { mine: true },
    );
    expect(answers().filter((text) => text.endsWith("Gewonnen"))).toHaveLength(
      2,
    );
    expect(
      page.getByRole("button", { name: "Umfrage beenden" }).query(),
    ).toBeNull();
    await tie.unmount();

    await show(message({ poll: poll([0, 0], 0, ended) }));
    expect(answers().join()).not.toContain("Gewonnen");
  });

  it("shows a vote at once, replaces and takes it back, and rolls a failed one back", async () => {
    await show(message({ poll: poll([0, 1], 1) }));
    let settle!: (next: Message) => void;
    answer = () => new Promise((resolve) => (settle = resolve));
    await answerButton(/^Ja/).click();
    expect(answers()).toEqual([
      "[x] Ja, 1 Stimme, 50 %",
      "Nein, 1 Stimme, 50 %",
    ]);
    await answerButton(/^Nein/).click();
    const replaced = ["Ja, 0 Stimmen, 0 %", "[x] Nein, 2 Stimmen, 100 %"];
    expect(answers()).toEqual(replaced);
    settle(message({ revision: 2, poll: poll([1, 1], 2, { mine: [0] }) }));
    await vi.waitFor(() =>
      expect(calls()).toEqual([
        "PUT /messages/m1/poll/votes/0",
        "PUT /messages/m1/poll/votes/1",
      ]),
    );
    expect(answers()).toEqual(replaced);

    stored = message({ revision: 3, poll: poll([0, 2], 2, { mine: [1] }) });
    settle(stored);
    answer = () =>
      Promise.reject(
        new ApiError("validation_failed", 422, "", { poll: "ended" }),
      );
    await answerButton(/^Nein/).click();
    await vi.waitFor(() =>
      expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual(
        ["Stimme nicht gespeichert. Diese Umfrage ist beendet."],
      ),
    );
    expect(calls().at(-1)).toBe("DELETE /messages/m1/poll/votes/1");
    await vi.waitFor(() => expect(answers()).toEqual(replaced));
  });

  it("takes several answers where it allows them, and without the right to react only a vote back", async () => {
    const several = await show(
      message({ poll: poll([1, 0], 1, { mine: [0], multiple: true }) }),
    );
    expect(shownText()).toContain("Mehrere Antworten möglich");
    answer = () => new Promise(() => {});
    await answerButton(/^Nein/).click();
    expect(answers()).toEqual([
      "[x] Ja, 1 Stimme, 100 %",
      "[x] Nein, 1 Stimme, 100 %",
    ]);
    await several.unmount();

    sent.api.mockClear();
    await show(message({ id: "m2", poll: poll([1, 0], 1, { mine: [0] }) }), {
      canReact: false,
    });
    (answerButton(/^Nein/).element() as HTMLElement).click();
    await answerButton(/^Ja/).click();
    expect(calls()).toEqual(["DELETE /messages/m2/poll/votes/0"]);
  });

  it("lists who voted, with the people I block folded at the end", async () => {
    answer = (path) => {
      if (path === "/users/me/blocks")
        return [{ id: "u3", name: "Cara", avatar_url: null, created_at: "" }];
      expect(path).toBe("/messages/m1/poll/votes/0");
      return {
        voters: [
          { id: "u3", name: "Cara", avatar_url: null },
          { id: "u2", name: "Bob", avatar_url: null },
        ],
      };
    };
    await show(message({ poll: poll([2, 0], 2) }));
    const count = page.getByRole("button", { name: /Stimmen für „Ja“$/ });
    await count.click();
    const dialog = page.getByRole("dialog", { name: "Stimmen für „Ja“" });
    await expect.element(dialog.getByText("Bob")).toBeVisible();
    await expect
      .element(dialog.getByText("Blockierte Person", { exact: true }))
      .toBeVisible();
    expect(dialog.getByText("Cara").query()).toBeNull();
    await dialog.getByRole("button", { name: "Anzeigen" }).click();
    await expect.element(dialog.getByText("Cara")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(count).toHaveFocus();
  });

  it("says that a broken list of voters could not be loaded, not that nobody voted", async () => {
    answer = (path) => (path === "/users/me/blocks" ? [] : {});
    await show(message({ poll: poll([2, 0], 2) }));
    await page.getByRole("button", { name: /Stimmen für „Ja“$/ }).click();
    const dialog = page.getByRole("dialog", { name: "Stimmen für „Ja“" });
    await expect
      .element(dialog.getByRole("button", { name: "Erneut versuchen" }))
      .toBeVisible();
  });

  it("is ended by its author or a moderator, who is asked first, and leaves the keyboard on the message", async () => {
    const theirs = await show(message({ poll: poll([1, 0], 1) }));
    const end = page.getByRole("button", { name: "Umfrage beenden" });
    expect(end.query()).toBeNull();
    await theirs.unmount();

    await show(message({ poll: poll([1, 0], 1) }), { canModerate: true });
    answer = () =>
      message({
        revision: 2,
        poll: poll([1, 0], 1, { ended_at: "2026-11-28T18:00:00Z" }),
      });
    (end.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    expect(useConfirm.getState().pending?.message).toBe(
      "Danach kann niemand mehr abstimmen.",
    );
    expect(calls()).toEqual([]);
    const { pending, answer: decide } = useConfirm.getState();
    decide(pending!.id, true);
    const row = page.getByRole("article");
    await vi.waitFor(() => expect(shownText()).toContain("Beendet"));
    expect(calls()).toEqual(["POST /messages/m1/poll/end"]);
    await expect.element(row).toHaveFocus();
  });
});

describe("what points at a poll", () => {
  it("is one line with the result and the way to the poll, which nobody wrote or can edit", async () => {
    const line = message({
      content: "The poll has ended.",
      system: {
        kind: "poll_ended",
        params: { question: "Pizza?", winners: ["Ja"] },
      },
      reply: {
        id: "m0",
        deleted: false,
        author: { id: "u1", name: "Ada" },
        excerpt: "Pizza?",
        has_poll: true,
      },
    });
    const there = await show(line, { mine: true });
    const text =
      "Die Umfrage „Pizza?“ ist beendet. Gewonnen hat „Ja“. Umfrage ansehen";
    expect(shownText()).toContain(text);
    expect(shownText()).not.toContain("Bob");
    expect(
      page.getByRole("button", { name: "Nachricht bearbeiten" }).query(),
    ).toBeNull();
    await page.getByRole("button", { name: "Umfrage ansehen" }).click();
    expect(jumpTo).toHaveBeenCalledExactlyOnceWith("m0");
    await there.unmount();

    await show({ ...line, reply: { id: "m0", deleted: true } });
    expect(shownText()).toContain("Gewonnen hat „Ja“.");
    expect(
      page.getByRole("button", { name: "Umfrage ansehen" }).query(),
    ).toBeNull();
  });

  it("names it with its plain question in a reply", async () => {
    await show(
      message({
        content: "Ich bin dabei",
        reply: {
          id: "m0",
          deleted: false,
          author: { id: "u1", name: "Ada" },
          excerpt: "**Pizza** <@u1>?",
          has_poll: true,
        },
      }),
    );
    expect(shownText()).toContain("AdaUmfrage: **Pizza** <@u1>?");
  });
});
