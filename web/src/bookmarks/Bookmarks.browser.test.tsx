// Saving messages for later and their reminders (GEL-120) against a server
// that keeps them: the menu in the real message pane, the button of the user
// panel with the "Saved" list, and the question when to remind.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    className,
  }: {
    children?: ReactNode;
    className?: string;
  }) => (
    <a href="#" className={className}>
      {children}
    </a>
  ),
  useNavigate: () => navigate,
}));

import { useSession } from "../auth/store.ts";
import { InboxPanel } from "../components/InboxPanel.tsx";
import { MessagePane } from "../components/MessagePane.tsx";
import { clearToasts } from "../components/toasts.ts";
import { Toasts } from "../components/Toasts.tsx";
import { UserPanel } from "../components/UserPanel.tsx";
import { setTimeFormat } from "../i18n/locale.ts";
import { localDateTime } from "../lib/localDateTime.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Message } from "../messages/types.ts";
import type { Bookmark, Mark, Saved } from "./api.ts";
import { closeSaved } from "./dialogStore.ts";
import { ReminderDialog } from "./ReminderDialog.tsx";
import "../components/ui/ui.css";
import "../index.css";
import "../components/chat.css";
import { signIn } from "../auth/session.testing.ts";
import { fakeRead } from "../messages/readState.testing.ts";

const HOUR = 3_600_000;
const bea = { id: "u2", name: "Bea", avatar_url: null };
const message = (id: string, content: string): Message => ({
  id,
  channel_id: "c1",
  author: bea,
  content,
  created_at: `2026-11-27T08:0${id.slice(1)}:00.000Z`,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
});
const messages = [
  message("m1", "Wer kommt mit?"),
  message("m2", "Treffpunkt ist um acht"),
];
const inChannel = (saved: Message): Saved => ({
  message: saved,
  server_id: "s1",
  server_name: "Verein",
  channel_name: "planung",
  channel_kind: "text",
  peer: null,
});
const row = (id: string, more: Partial<Bookmark> = {}): Bookmark => ({
  message_id: id,
  remind_at: null,
  due: false,
  created_at: "2026-12-01T08:00:00.000Z",
  saved: inChannel(messages.find((known) => known.id === id) ?? messages[0]!),
  ...more,
});
const read = fakeRead({
  read_message_id: "m2",
  read_at: "2026-11-27T08:02:00Z",
  read_order: 2,
  latest_order: 2,
});

/** What the server says of unread messages. */
let unread: ReadState[];

type Body = { remind_at?: string | null };
/** What the server has, the newest first. */
let rows: Bookmark[];
/** What it answers to the next change instead of doing it. */
let refusal: { status: number; error: string } | null;
let changes: { method: string; id: string; body: Body }[];

const markOf = ({ message_id, remind_at, due }: Bookmark): Mark => ({
  message_id,
  remind_at,
  due,
});

function change(method: string, id: string, body: Body): Mark | null {
  const known = rows.find((bookmark) => bookmark.message_id === id);
  if (method === "DELETE") {
    rows = rows.filter((bookmark) => bookmark !== known);
    return null;
  }
  const changed = {
    ...(known ?? row(id)),
    ...("remind_at" in body
      ? { remind_at: body.remind_at ?? null, due: false }
      : {}),
  };
  rows = known
    ? rows.map((bookmark) => (bookmark === known ? changed : bookmark))
    : [changed, ...rows];
  return markOf(changed);
}

function answer(method: string, path: string, body: Body): [unknown, number?] {
  if (path === "/api/me/bookmarks/marks") return [{ marks: rows.map(markOf) }];
  if (path === "/api/me/bookmarks") return [{ bookmarks: rows }];
  if (path.startsWith("/api/me/bookmarks/")) {
    const id = path.split("/").at(-1)!;
    changes.push({ method, id, body });
    const refused = refusal;
    refusal = null;
    return refused
      ? [{ error: refused.error }, refused.status]
      : [change(method, id, body)];
  }
  if (path === "/api/channels/c1/messages")
    return [{ messages, has_more: false }];
  if (path === "/api/channels/c1/read") return [read];
  if (path === "/api/messages/unread") return [unread];
  return [[]];
}

beforeEach(() => {
  rows = [];
  unread = [];
  refusal = null;
  changes = [];
  navigate.mockClear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), location.href);
      const [body, status = 200] = answer(
        init.method ?? "GET",
        pathname,
        init.body ? (JSON.parse(String(init.body)) as Body) : {},
      );
      return body === null
        ? new Response(null, { status: 204 })
        : Response.json(body, { status });
    }),
  );
  // Not `login`: it would sign the test pages beside this one out.
  signIn("u1", "Ada");
});

afterEach(() => {
  setTimeFormat("auto");
  closeSaved();
  clearToasts();
  useSession.setState({ status: "unknown", user: null });
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function open() {
  await render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 560, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canSendFiles
          canReact
        />
        <UserPanel />
      </div>
      <InboxPanel />
      <ReminderDialog />
      <Toasts>{null}</Toasts>
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Wer kommt mit?")).toBeVisible();
  await expect.element(panelButton()).toBeVisible();
}

const panelButton = () => page.getByRole("button", { name: /^Gespeichert/ });
const marks = () =>
  page.getByRole("img", { name: "Gespeichert", exact: true }).elements().length;
const entry = (name: string) =>
  page.getByRole("menu").getByRole("menuitem", { name, exact: true });
async function menuOf(text: string) {
  await page
    .getByRole("article")
    .filter({ hasText: text })
    .click({ button: "right" });
  await expect.element(page.getByRole("menu")).toBeVisible();
}
const question = () => page.getByRole("dialog", { name: "Erinnerung" });
const list = () => page.getByRole("tabpanel", { name: "Gespeichert" });
const inList = (text: string) =>
  list().getByRole("article").filter({ hasText: text });
const ahead = (at: string | null | undefined) =>
  Date.parse(String(at)) - Date.now();

describe("a message's menu", () => {
  it("saves the message, marks it, and takes it out again", async () => {
    await open();
    expect(marks()).toBe(0);
    await menuOf("Wer kommt mit?");
    await entry("Für später speichern").click();
    await expect.poll(marks).toBe(1);
    expect(changes).toEqual([{ method: "PUT", id: "m1", body: {} }]);

    await menuOf("Wer kommt mit?");
    await entry("Aus „Gespeichert“ entfernen").click();
    await expect.poll(marks).toBe(0);
    expect(rows).toEqual([]);
  });

  it("marks a message grouped under the one above it too", async () => {
    rows = [row("m2")];
    await open();
    await expect.poll(marks).toBe(1);
  });

  it("saves the message with a reminder in three hours, and changes it", async () => {
    await open();
    await menuOf("Wer kommt mit?");
    await entry("Mehr").click();
    await entry("Erinnern …").click();
    for (const name of ["In 30 Min.", "In 1 Std.", "Morgen um 09:00"])
      await expect
        .element(question().getByRole("button", { name }))
        .toBeVisible();
    await question().getByRole("button", { name: "In 3 Std." }).click();
    await expect.element(question()).not.toBeInTheDocument();
    await expect.poll(marks).toBe(1);
    expect(Math.abs(ahead(rows[0]!.remind_at) - 3 * HOUR)).toBeLessThan(60_000);

    const later = new Date(Date.now() + 48 * HOUR);
    later.setSeconds(0, 0);
    await menuOf("Wer kommt mit?");
    await entry("Mehr").click();
    await entry("Erinnerung ändern …").click();
    await question()
      .getByRole("button", { name: "Datum und Uhrzeit wählen …" })
      .click();
    await question()
      .getByLabelText("Datum und Uhrzeit")
      .fill(localDateTime(later));
    await question()
      .getByRole("button", { name: "Erinnern", exact: true })
      .click();
    await expect.element(question()).not.toBeInTheDocument();
    expect(rows[0]!.remind_at).toBe(later.toISOString());
    expect(changes.map(({ method }) => method)).toEqual(["PUT", "PATCH"]);
  });

  it("names the reminder's times on the account's 12-hour clock", async () => {
    setTimeFormat("h12");
    await open();
    await menuOf("Wer kommt mit?");
    await entry("Mehr").click();
    await entry("Erinnern …").click();
    await expect
      .element(question().getByRole("button", { name: "Morgen um 9:00 AM" }))
      .toBeVisible();
  });

  it("says at the limit to remove some first, and keeps the question open", async () => {
    const full = "Höchstens 500 gespeichert. Entferne zuerst eine.";
    await open();
    refusal = { status: 409, error: "bookmarks_full" };
    await menuOf("Wer kommt mit?");
    await entry("Für später speichern").click();
    await expect.element(page.getByText(full, { exact: false })).toBeVisible();
    expect(marks()).toBe(0);

    refusal = { status: 409, error: "bookmarks_full" };
    await menuOf("Wer kommt mit?");
    await entry("Mehr").click();
    await entry("Erinnern …").click();
    await question().getByRole("button", { name: "In 1 Std." }).click();
    await expect.element(question().getByRole("alert")).toHaveTextContent(full);
  });

  it("refuses a time that is past or over a year ahead", async () => {
    await open();
    await menuOf("Wer kommt mit?");
    await entry("Mehr").click();
    await entry("Erinnern …").click();
    await question()
      .getByRole("button", { name: "Datum und Uhrzeit wählen …" })
      .click();
    const when = question().getByLabelText("Datum und Uhrzeit");
    const confirm = question().getByRole("button", {
      name: "Erinnern",
      exact: true,
    });
    await when.fill(localDateTime(new Date(Date.now() - HOUR)));
    await confirm.click();
    await expect
      .element(question().getByText("Wähle eine spätere Zeit."))
      .toBeVisible();
    await when.fill(localDateTime(new Date(Date.now() + 400 * 24 * HOUR)));
    await confirm.click();
    await expect
      .element(question().getByText("Höchstens ein Jahr im Voraus."))
      .toBeVisible();
    expect(changes).toEqual([]);
  });
});

describe("the Saved list", () => {
  it("shows the bookmarks newest first, with place, author and reminder", async () => {
    rows = [
      row("m2", {
        remind_at: new Date(Date.now() - HOUR).toISOString(),
        due: true,
      }),
      row("m1"),
      row("m9", {
        saved: {
          ...inChannel(message("m9", "Nur für dich")),
          server_id: null,
          server_name: null,
          channel_name: null,
          channel_kind: "dm",
          peer: bea,
        },
      }),
      row("m8", {
        saved: {
          ...inChannel(message("m8", "Samstag um neun")),
          server_id: null,
          server_name: null,
          channel_name: "Wanderfreunde",
          channel_kind: "group",
          peer: null,
        },
      }),
    ];
    await open();
    await expect
      .element(panelButton())
      .toHaveAccessibleName("Gespeichert, 1 Erinnerung fällig");
    await panelButton().click();
    await expect.element(inList("Treffpunkt ist um acht")).toBeVisible();
    const shown = list()
      .getByRole("article")
      .elements()
      .map((article) => article.textContent);
    expect(shown).toHaveLength(4);
    expect(shown[0]).toContain("#planung, Verein");
    expect(shown[0]).toContain("Bea");
    expect(shown[0]).toContain("Fällig seit:");
    expect(shown[1]).toContain("Wer kommt mit?");
    expect(shown[1]).not.toContain("Erledigt");
    expect(shown[2]).toContain("@Bea");
    expect(shown[2]).toContain("Nur für dich");
    expect(shown[3]).toContain("Wanderfreunde");
    expect(shown[3]).toContain("Samstag um neun");
  });

  // GEL-264
  it("names only the forum of a post whose content warning is not confirmed", async () => {
    unread = [
      read,
      { ...read, channel_id: "f1", content_hidden: true },
      { ...read, channel_id: "f2" },
    ];
    rows = [
      row("m1", {
        saved: {
          ...inChannel({ ...messages[0]!, channel_id: "p1" }),
          channel_name: "Er stirbt am Ende?",
          channel_kind: "post",
          forum_name: "filme",
          forum_id: "f1",
        },
      }),
      row("m2", {
        saved: {
          ...inChannel({ ...messages[1]!, channel_id: "p2" }),
          channel_name: "Wer hat Zeit?",
          channel_kind: "post",
          forum_name: "hilfe",
          forum_id: "f2",
        },
      }),
    ];
    await open();
    await panelButton().click();
    await expect
      .element(list().getByText("hilfe › Wer hat Zeit?, Verein"))
      .toBeVisible();
    await expect.element(list().getByText("filme, Verein")).toBeVisible();
    expect(list().element().textContent).not.toContain("Er stirbt");
  });

  it("ends a due reminder with Erledigt and keeps the bookmark", async () => {
    rows = [
      row("m1", {
        remind_at: new Date(Date.now() - HOUR).toISOString(),
        due: true,
      }),
    ];
    await open();
    await panelButton().click();
    await inList("Wer kommt mit?")
      .getByRole("button", { name: "Erledigt" })
      .click();
    await expect
      .element(inList("Wer kommt mit?").getByText(/Fällig seit/))
      .not.toBeInTheDocument();
    expect(changes).toEqual([
      { method: "PATCH", id: "m1", body: { remind_at: null } },
    ]);
    expect(rows).toHaveLength(1);
    await page.getByRole("button", { name: "Schließen" }).click();
    await expect.element(panelButton()).toHaveAccessibleName("Gespeichert");
  });

  it("changes a reminder and removes a bookmark", async () => {
    rows = [row("m1")];
    await open();
    await panelButton().click();
    await inList("Wer kommt mit?")
      .getByRole("button", { name: "Erinnern …" })
      .click();
    await question().getByRole("button", { name: "In 30 Min." }).click();
    await expect
      .element(inList("Wer kommt mit?").getByText(/^Erinnerung: /))
      .toBeVisible();
    await inList("Wer kommt mit?")
      .getByRole("button", { name: "Entfernen" })
      .click();
    await expect
      .element(list().getByText("Keine gespeicherten Nachrichten."))
      .toBeVisible();
    await expect.poll(marks).toBe(0);
  });

  it("jumps to the message", async () => {
    rows = [row("m1")];
    await open();
    await panelButton().click();
    await inList("Wer kommt mit?")
      .getByRole("button", { name: "Springen: Bea, Wer kommt mit?" })
      .click();
    await expect.element(list()).not.toBeInTheDocument();
    expect(navigate).toHaveBeenCalledExactlyOnceWith({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: "s1", channelId: "c1" },
      search: { m: "m1" },
    });
  });

  it("says of a message out of reach only that, and can remove it", async () => {
    rows = [row("m7", { saved: null })];
    await open();
    await panelButton().click();
    const gone = inList("Nachricht nicht mehr verfügbar");
    await expect.element(gone).toBeVisible();
    expect(
      gone
        .getByRole("button")
        .elements()
        .map((button) => button.getAttribute("aria-label")),
    ).toEqual(["Entfernen"]);
    await gone.getByRole("button", { name: "Entfernen" }).click();
    await expect
      .element(list().getByText("Keine gespeicherten Nachrichten."))
      .toBeVisible();
  });
});
