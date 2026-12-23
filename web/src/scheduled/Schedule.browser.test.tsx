// Scheduled messages (GEL-96) against a server that keeps a list: the real
// message pane with its composer and the line above it, and the list.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    to,
    params,
    children,
    className,
  }: {
    to: string;
    params: Record<string, string>;
    children?: ReactNode;
    className?: string;
  }) => (
    <a
      href={to.replace(/\$(\w+)/g, (_, name: string) => params[name] ?? "")}
      className={className}
    >
      {children}
    </a>
  ),
}));

import { useSession } from "../auth/store.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useConfirm } from "../components/confirm.ts";
import { MessagePane } from "../components/MessagePane.tsx";
import { setTimeFormat } from "../i18n/locale.ts";
import { localDateTime } from "../lib/localDateTime.ts";
import { saveDraft } from "../messages/drafts.ts";
import { resetPendingMessages } from "../messages/pending.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Scheduled } from "./api.ts";
import { closeScheduled, openScheduled } from "./dialogStore.ts";
import { ScheduledDialog } from "./ScheduledDialog.tsx";
import "../components/ui/ui.css";
import "../index.css";
import "../components/chat.css";

const user = {
  id: "u1",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  locale: "de" as const,
};
const question = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Wer kommt mit?",
  created_at: "2026-11-27T08:00:00.000Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
};
const gif = {
  provider: "klipy",
  slug: "hund",
  title: "Hund",
  width: 200,
  height: 150,
  url: "https://static.klipy.com/hund.webp",
  still: null,
};
const HOUR = 3_600_000;
const inHours = (hours: number) => new Date(Date.now() + hours * HOUR);
const file = (filename: string) => ({
  id: filename,
  filename,
  content_type: "text/plain",
  size: 4,
});

function scheduled(row: Partial<Scheduled> & { id: string }): Scheduled {
  return {
    channel_id: "c1",
    target: {
      kind: "channel",
      server_id: "s1",
      server_name: "Verein",
      channel_name: "planung",
    },
    content: "Bis gleich",
    attachments: [],
    reply_to: null,
    send_at: inHours(2).toISOString(),
    created_at: "2026-11-27T08:00:00.000Z",
    failure: null,
    ...row,
  };
}

/** Read to its end. Any other answer to "mark as read" puts a notice over the
 * chat 600 ms after it opened, which moves what a test is clicking. */
const read: ReadState = {
  channel_id: "c1",
  server_id: "s1",
  read_message_id: "m1",
  read_at: "2026-11-27T08:00:00Z",
  read_order: 1,
  membership_at: "2026-11-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
};

type Body = Record<string, unknown>;
const verein: Body = {
  id: "s1",
  name: "Verein",
  owner_id: "u2",
  icon_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
/** The server's list. */
let rows: Scheduled[];
/** What it answers to the next change instead of doing it. */
let refusal: { status: number; error: string } | null;
/** What the server says of unread messages. */
let unread: ReadState[];
/** The server of channel c1, as far as it answers. */
let server: Body;
/** Holds the answer to a change back until it settles. */
let held: Promise<void> | null;
let changes: { method: string; path: string; body: Body }[];
let uploads: number;

function change(method: string, path: string, body: Body): unknown {
  const id = path.split("/")[4];
  if (method === "POST" && !id) {
    const row = scheduled({
      id: "new",
      content: String(body.content),
      send_at: String(body.send_at),
    });
    rows = [...rows, row];
    return row;
  }
  const row = rows.find((known) => known.id === id)!;
  if (method === "PATCH") {
    const changed = { ...row, ...body };
    if (body.send_at) changed.failure = null;
    rows = rows.map((known) => (known === row ? changed : known));
    return changed;
  }
  rows = rows.filter((known) => known !== row);
  return method === "DELETE" ? null : question;
}

async function answer(
  method: string,
  path: string,
  body: Body,
): Promise<[unknown, number?]> {
  if (path.startsWith("/api/me/scheduled")) {
    if (method === "GET") return [{ messages: rows }];
    changes.push({ method, path, body });
    await held;
    const refused = refusal;
    refusal = null;
    return refused
      ? [{ error: refused.error }, refused.status]
      : [change(method, path, body)];
  }
  if (path === "/api/servers/s1") return [server];
  if (path === "/api/channels/c1/messages")
    return [{ messages: [question], has_more: false }];
  if (path === "/api/channels/c1/read") return [read];
  if (path === "/api/messages/unread") return [unread];
  if (path === "/api/channels/c1/attachments") {
    uploads += 1;
    return [
      {
        id: `upload-${uploads}`,
        upload_url: "https://objects.test/put",
        headers: {},
      },
    ];
  }
  if (path === "/api/gifs") return [{ enabled: true, provider: "klipy" }];
  if (path === "/api/gifs/favourites") return [{ gifs: [], max: 100 }];
  if (path === "/api/gifs/trending") return [{ gifs: [gif], next_page: null }];
  return [[]];
}

beforeEach(() => {
  rows = [];
  unread = [];
  refusal = null;
  server = {};
  held = null;
  changes = [];
  uploads = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), location.href);
      const [body, status = 200] = await answer(
        init.method ?? "GET",
        pathname,
        init.body ? (JSON.parse(String(init.body)) as Body) : {},
      );
      return body === null
        ? new Response(null, { status: 204 })
        : new Response(JSON.stringify(body), {
            status,
            headers: { "Content-Type": "application/json" },
          });
    }),
  );
  // The storage takes every file at once.
  vi.spyOn(XMLHttpRequest.prototype, "status", "get").mockReturnValue(200);
  vi.spyOn(XMLHttpRequest.prototype, "send").mockImplementation(function (
    this: XMLHttpRequest,
  ) {
    this.onload?.(new ProgressEvent("load"));
  });
  resetPendingMessages();
  // Not `login`: it would sign the test pages beside this one out.
  useSession.setState({ status: "authenticated", user });
});

afterEach(() => {
  setTimeFormat("auto");
  closeScheduled();
  useConfirm.setState({ pending: null });
  useSession.setState({ status: "unknown", user: null });
  resetPendingMessages();
  // The files and the GIF are kept in memory only.
  saveDraft("u1", "c1", { text: "", files: [], gif: undefined });
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open(pane: Partial<Parameters<typeof MessagePane>[0]> = {}) {
  await render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canSendFiles
          canReact
          {...pane}
        />
      </div>
      <ScheduledDialog />
      <ConfirmHost />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Wer kommt mit?")).toBeVisible();
}

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });
const field = () =>
  page.getByRole("combobox", { name: "Nachricht an #planung" });
const arrow = () => button("Planen…");
const menu = () => page.getByRole("menu", { name: "Nachricht planen" });
const entry = (name: string) => menu().getByRole("menuitem", { name });
const attach = (...files: File[]) =>
  userEvent.upload(document.querySelector("input[type=file]")!, files);
const created = () => changes.filter(({ method }) => method === "POST");

describe("the composer", () => {
  it("schedules what it holds: text, files with their texts, and a reply", async () => {
    await open();
    await page.getByText("Wer kommt mit?").hover();
    await button("Antworten").click();
    await attach(
      new File(["Text"], "plan.txt", { type: "text/plain" }),
      new File(["Bild"], "foto.png", { type: "image/png" }),
    );
    await button("Anhang bearbeiten: foto.png").click();
    await page
      .getByRole("textbox", { name: "Beschreibung (Alt-Text)" })
      .fill("Ein Hund");
    await page.getByRole("checkbox", { name: "Als Spoiler markieren" }).click();
    await button("Speichern").click();
    await field().fill("Ich ");
    const from = Date.now();
    await arrow().click();
    await entry("In 1 Stunde").click();

    await expect.element(page.getByText("1 Nachricht geplant")).toBeVisible();
    expect(created()).toEqual([
      {
        method: "POST",
        path: "/api/me/scheduled",
        body: {
          channel_id: "c1",
          send_at: expect.any(String),
          content: "Ich",
          attachment_ids: ["upload-1", "upload-2"],
          attachment_descriptions: { "upload-2": "Ein Hund" },
          attachment_spoilers: { "upload-2": true },
          reply_to: "m1",
          reply_mention: true,
        },
      },
    ]);
    // To the minute.
    const ahead = Date.parse(String(created()[0]!.body.send_at)) - from;
    expect(ahead).toBeGreaterThan(HOUR - 60_000);
    expect(ahead).toBeLessThan(HOUR + 60_000);
    await expect.element(field()).toHaveValue("");
    await expect
      .element(page.getByRole("list", { name: "Anhänge" }))
      .not.toBeInTheDocument();
    await expect
      .element(page.getByText(/^Antwort an Bea/))
      .not.toBeInTheDocument();
  });

  it("names the menu's times on the account's 12-hour clock", async () => {
    setTimeFormat("h12");
    await open();
    await field().fill("Guten Morgen");
    await arrow().click();
    await expect.element(entry("Morgen um 9:00 AM")).toBeVisible();
  });

  it("takes a time from the dialog, which a right click leads to as well", async () => {
    await open();
    await field().fill("Guten Morgen");
    await button("Senden").click({ button: "right" });
    await entry("Datum und Uhrzeit wählen…").click();
    const when = page.getByLabelText("Datum und Uhrzeit");
    await when.fill(localDateTime(inHours(31 * 24)));
    await button("Planen").click();
    await expect
      .element(page.getByText("Du kannst höchstens 30 Tage im Voraus planen."))
      .toBeVisible();
    await when.fill(localDateTime(inHours(-1)));
    await button("Planen").click();
    await expect
      .element(page.getByText(/mindestens eine Minute in der Zukunft/))
      .toBeVisible();
    expect(changes).toEqual([]);

    const at = localDateTime(inHours(50));
    await when.fill(at);
    await button("Planen").click();
    await expect.poll(created).toHaveLength(1);
    expect(created()[0]!.body.send_at).toBe(new Date(at).toISOString());
  });

  it("keeps the draft when the server refuses, and says why", async () => {
    await open();
    await attach(new File(["Text"], "plan.txt", { type: "text/plain" }));
    await field().fill("Guten Morgen");
    refusal = { status: 409, error: "scheduled_full" };
    await arrow().click();
    await entry("Morgen um 09:00").click();
    await expect
      .element(
        page.getByText(
          "Du hast schon 25 geplante Nachrichten. Sende oder lösche zuerst eine.",
        ),
      )
      .toBeVisible();
    await expect.element(field()).toHaveValue("Guten Morgen");
    await expect
      .element(
        page.getByRole("list", { name: "Anhänge" }).getByText("plan.txt"),
      )
      .toBeVisible();
    // The file that is up is not sent up again.
    await arrow().click();
    await entry("Morgen um 09:00").click();
    await expect.element(field()).toHaveValue("");
    expect(uploads).toBe(1);
  });

  it("neither sends nor schedules again while it schedules", async () => {
    await open();
    await field().fill("Guten Morgen");
    let go = () => {};
    held = new Promise((resolve) => (go = resolve));
    await arrow().click();
    await entry("In 1 Stunde").click();
    await expect.element(button("Senden")).toBeDisabled();
    await expect.element(arrow()).toBeDisabled();
    go();
    await expect.element(field()).toHaveValue("");
    expect(created()).toHaveLength(1);
  });

  it("does not schedule a GIF, and says so at the arrow", async () => {
    await open();
    await field().fill("Schau mal");
    await button("GIF senden").click();
    await button("GIF: Hund").click();
    await expect.element(button("GIF: Hund entfernen")).toBeVisible();
    await expect.element(arrow()).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(arrow())
      .toHaveAttribute("title", "Ein GIF lässt sich nicht planen.");
    await arrow().click({ force: true });
    await expect.element(menu()).not.toBeInTheDocument();
  });

  it("schedules what a slash command writes, not one that opens something", async () => {
    await open();
    await field().fill("/msg Bea");
    await expect.element(button("Senden")).toBeEnabled();
    await expect.element(arrow()).toBeDisabled();
    await field().fill("/me winkt");
    await arrow().click();
    await entry("In 1 Stunde").click();
    await expect.poll(created).toHaveLength(1);
    expect(created()[0]!.body.content).toBe("*winkt*");
  });

  it("asks before it schedules an @everyone in a large server", async () => {
    await open({
      canMentionEveryone: true,
      members: Array.from({ length: 26 }, (_, n) => ({
        id: `u${n + 1}`,
        name: `P${n}`,
      })),
      notify: { scope: "channel", id: "c1", name: "#planung", serverId: "s1" },
    });
    // Who will be online then is not known.
    const question = page.getByText("Das benachrichtigt bis zu 25 Personen.");
    await field().fill("Essen um 12 @here ");
    await arrow().click();
    await entry("In 1 Stunde").click();
    await expect.element(question).toBeVisible();
    await expect.element(button("Planen")).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(question).not.toBeInTheDocument();
    await expect.element(field()).toHaveValue("Essen um 12 @here ");
    expect(changes).toEqual([]);

    const from = Date.now();
    await arrow().click();
    await entry("In 1 Stunde").click();
    await expect.element(button("Planen")).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByText("1 Nachricht geplant")).toBeVisible();
    expect(created()).toHaveLength(1);
    expect(created()[0]!.path).toBe("/api/me/scheduled");
    expect(created()[0]!.body.content).toBe("Essen um 12 @here");
    expect(
      Date.parse(String(created()[0]!.body.send_at)) - from,
    ).toBeGreaterThan(HOUR - 60_000);
    await expect.element(question).not.toBeInTheDocument();
    await expect.element(field()).toHaveValue("");
    await expect.element(field()).toHaveFocus();
  });

  it("does not schedule a text command", async () => {
    await open();
    await field().fill("s/mit/nach");
    await expect.element(arrow()).toBeDisabled();
    await field().fill("+👍");
    await expect.element(arrow()).toBeDisabled();
  });
});

describe("the line above the composer", () => {
  const show = () => button("Anzeigen");

  it("counts this conversation's waiting and failed messages and opens the list", async () => {
    rows = [
      scheduled({ id: "a" }),
      scheduled({ id: "b" }),
      scheduled({ id: "c", failure: "files" }),
      scheduled({ id: "d", channel_id: "c2" }),
    ];
    // Also where the account may not write any more.
    await open({ canSend: false });
    await expect.element(page.getByText("2 Nachrichten geplant")).toBeVisible();
    await expect
      .element(
        page.getByText("Geplant: 1 Nachricht konnte nicht gesendet werden"),
      )
      .toBeVisible();
    await show().click();
    await expect
      .element(page.getByRole("dialog", { name: "Geplante Nachrichten" }))
      .toBeVisible();
  });

  it("is not there without any", async () => {
    rows = [scheduled({ id: "d", channel_id: "c2" })];
    await open();
    await field().fill("Da");
    await expect.element(arrow()).toBeVisible();
    await expect.element(show()).not.toBeInTheDocument();
  });
});

describe("the list", () => {
  const dialog = () =>
    page.getByRole("dialog", { name: "Geplante Nachrichten" });
  const row = (text: string) =>
    dialog().getByRole("article").filter({ hasText: text });
  const act = (text: string, name: string) =>
    row(text).getByRole("button", { name, exact: true });

  async function openList(...list: Scheduled[]) {
    rows = list;
    await open();
    openScheduled();
    await expect.element(dialog()).toBeVisible();
  }

  it("shows every conversation's, the failed ones first and why", async () => {
    await openList(
      scheduled({
        id: "late",
        content: "Spät",
        send_at: inHours(72).toISOString(),
      }),
      scheduled({
        id: "early",
        content: "Hallo <@00000000-0000-4000-8000-000000000002>",
        channel_id: "dm1",
        target: {
          kind: "dm",
          peer: {
            id: "00000000-0000-4000-8000-000000000002",
            name: "Bea",
            avatar_url: null,
          },
        },
        attachments: [file("plan.txt")],
        reply_to: "m1",
      }),
      scheduled({
        id: "gone",
        content: "Weg",
        channel_id: null,
        target: { kind: "dm", peer: null },
        failure: "no_access",
      }),
      scheduled({
        id: "odd",
        content: "Neu",
        send_at: inHours(3).toISOString(),
        failure: "something_newer",
      }),
    );
    await expect.element(dialog().getByRole("article")).toHaveLength(4);
    const texts = dialog()
      .getByRole("article")
      .elements()
      .map((element) => element.textContent);
    expect(texts[0]).toContain("Gelöschte Unterhaltung");
    expect(texts[0]).toContain(
      "Konnte nicht gesendet werden: Du hast keinen Zugriff mehr auf diese Unterhaltung.",
    );
    expect(texts[1]).toContain(
      "Konnte nicht gesendet werden: Der Server hat sie abgelehnt.",
    );
    expect(texts[2]).toContain("Hallo @Bea");
    expect(texts[2]).toContain("plan.txt");
    expect(texts[2]).toContain("Antwort");
    expect(texts[3]).toContain("Spät");
    await expect
      .element(row("Hallo").getByRole("link", { name: "@Bea" }))
      .toHaveAttribute("href", "/d/dm1");
    await expect
      .element(row("Spät").getByRole("link", { name: "#planung · Verein" }))
      .toHaveAttribute("href", "/s/s1/c/c1");
    // There is nowhere left to send it to.
    await expect.element(act("Weg", "Löschen")).toBeVisible();
    await expect.element(act("Weg", "Jetzt senden")).not.toBeInTheDocument();
  });

  it("names a group by its name, else as a group, and links to it", async () => {
    await openList(
      scheduled({
        id: "named",
        content: "Samstag?",
        channel_id: "g1",
        target: { kind: "group", name: "Wanderfreunde" },
      }),
      scheduled({
        id: "unnamed",
        content: "Sonntag?",
        channel_id: "g2",
        target: { kind: "group" },
        send_at: inHours(5).toISOString(),
      }),
    );
    await expect
      .element(row("Samstag?").getByRole("link", { name: "Wanderfreunde" }))
      .toHaveAttribute("href", "/d/g1");
    await expect
      .element(row("Sonntag?").getByRole("link", { name: "Gruppe" }))
      .toHaveAttribute("href", "/d/g2");
  });

  it("sends now, and says there what is in the way", async () => {
    await openList(scheduled({ id: "a", content: "Los", failure: "blocked" }));
    refusal = { status: 403, error: "blocked" };
    await act("Los", "Jetzt senden").click();
    await expect.element(row("Los").getByRole("alert")).toBeVisible();
    await act("Los", "Jetzt senden").click();
    await expect
      .element(dialog().getByText("Keine geplanten Nachrichten."))
      .toBeVisible();
    expect(changes.map(({ method, path }) => `${method} ${path}`)).toEqual([
      "POST /api/me/scheduled/a/send",
      "POST /api/me/scheduled/a/send",
    ]);
  });

  it("changes the text, which may be empty only beside files", async () => {
    await openList(scheduled({ id: "a", content: "Alt" }));
    await act("Alt", "Bearbeiten").click();
    const text = dialog().getByRole("combobox");
    await text.fill("");
    await expect
      .element(dialog().getByRole("button", { name: "Speichern" }))
      .toBeDisabled();
    await text.fill("Neu");
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect.element(act("Neu", "Bearbeiten")).toBeVisible();
    expect(changes).toEqual([
      {
        method: "PATCH",
        path: "/api/me/scheduled/a",
        body: { content: "Neu" },
      },
    ]);
  });

  it("takes a mention as one while the text changes", async () => {
    await openList(
      scheduled({
        id: "a",
        content: "Hallo <@00000000-0000-4000-8000-000000000002>",
        channel_id: "dm1",
        target: {
          kind: "dm",
          peer: {
            id: "00000000-0000-4000-8000-000000000002",
            name: "Bea",
            avatar_url: null,
          },
        },
      }),
    );
    await act("Hallo", "Bearbeiten").click();
    const text = dialog().getByRole("combobox");
    await expect.element(text).toHaveValue("Hallo @Bea");
    await userEvent.keyboard("{Backspace}");
    await expect.element(text).toHaveValue("Hallo ");
  });

  it("shows the server's own emoji, and edits them as `:name:`", async () => {
    const id = "00000000-0000-4000-8000-0000000000e1";
    server = {
      ...verein,
      emoji: [
        {
          id,
          name: "party",
          url: "data:image/gif;base64,R0lGODlhAQABAAAAACw=",
          uploader_id: null,
          created_at: "2026-11-27T08:00:00.000Z",
        },
      ],
    };
    await openList(scheduled({ id: "a", content: `Los <:party:${id}>` }));
    await expect
      .element(row("Los").getByRole("img", { name: ":party:" }))
      .toBeInTheDocument();
    await act("Los", "Bearbeiten").click();
    const text = dialog().getByRole("combobox");
    await expect.element(text).toHaveValue("Los :party:");
    await userEvent.keyboard(" :par");
    await expect
      .element(page.getByRole("option", { name: ":party:" }))
      .toBeVisible();
    await userEvent.keyboard("{Tab}");
    await expect.element(text).toHaveValue("Los :party: :party: ");
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect.element(act("Los", "Bearbeiten")).toBeVisible();
    expect(changes[0]!.body).toEqual({
      content: `Los <:party:${id}> <:party:${id}>`,
    });
  });

  it("suggests in a forum post only who sees the forum (GEL-272)", async () => {
    const member = (user_id: string, name: string) => ({
      user_id,
      name,
      username: name.toLowerCase(),
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "2026-01-01T00:00:00.000Z",
      deactivated: false,
      bot: false,
      role: "member",
      role_ids: [],
    });
    server = {
      ...verein,
      member_permissions: ["view_channels"],
      channels: [
        {
          id: "f1",
          server_id: "s1",
          category_id: null,
          name: "hilfe",
          kind: "forum",
          created_at: "2026-01-01T00:00:00.000Z",
          limited: true,
          role_ids: [],
          member_ids: ["u1", "u3"],
          user_limit: null,
          audio_quality: "standard",
          topic: null,
          content_warning: null,
        },
      ],
      members: [
        member("u1", "Ada"),
        { ...member("u2", "Bea"), role: "owner" },
        member("u3", "Carla"),
        member("u4", "Carl"),
      ],
    };
    await openList(
      scheduled({
        id: "a",
        content: "Hallo",
        channel_id: "p1",
        target: {
          kind: "channel",
          server_id: "s1",
          server_name: "Verein",
          channel_name: "Wer kommt?",
          forum_name: "hilfe",
          forum_id: "f1",
        },
      }),
    );
    await act("Hallo", "Bearbeiten").click();
    await userEvent.keyboard(" @Car");
    await expect
      .element(page.getByRole("option", { name: /Carla/ }))
      .toBeVisible();
    expect(page.getByRole("option").elements()).toHaveLength(1);
  });

  // GEL-264
  it.each([
    ["only its forum before", true, "hilfe · Verein"],
    ["its title after", false, "hilfe › Wer kommt? · Verein"],
  ])(
    "names of a post %s the forum's content warning is confirmed",
    async (_, content_hidden, named) => {
      unread = [read, { ...read, channel_id: "f1", content_hidden }];
      await openList(
        scheduled({
          id: "a",
          channel_id: "p1",
          target: {
            kind: "channel",
            server_id: "s1",
            server_name: "Verein",
            channel_name: "Wer kommt?",
            forum_name: "hilfe",
            forum_id: "f1",
          },
        }),
      );
      await expect.element(dialog().getByText(named)).toBeVisible();
      if (content_hidden)
        expect(dialog().element().textContent).not.toContain("Wer kommt?");
    },
  );

  it("keeps the order of what is typed right after a pick", async () => {
    await openList(scheduled({ id: "a", content: "Alt" }));
    await act("Alt", "Bearbeiten").click();
    const text = dialog().getByRole("combobox");
    await expect.element(text).toHaveFocus();
    await userEvent.keyboard(" :grinsendes_g");
    await expect
      .element(page.getByRole("listbox", { name: "Emojis" }))
      .toBeVisible();
    // No frame is drawn between the pick and the next key.
    const held: FrameRequestCallback[] = [];
    const frame = vi
      .spyOn(window, "requestAnimationFrame")
      .mockImplementation((callback) => held.push(callback));
    try {
      await userEvent.keyboard("{Tab}a");
    } finally {
      frame.mockRestore();
    }
    for (const callback of held) callback(performance.now());
    await userEvent.keyboard("b");
    await expect.element(text).toHaveValue("Alt 😀 ab");
  });

  it("moves a failed message, which then waits again", async () => {
    await openList(scheduled({ id: "a", content: "Los", failure: "files" }));
    const reason = () =>
      row("Los").getByText(
        "Konnte nicht gesendet werden: Eine Datei fehlt oder ist nicht erlaubt.",
      );
    await expect.element(reason()).toBeVisible();
    await act("Los", "Verschieben").click();
    const move = page.getByRole("dialog", { name: "Nachricht verschieben" });
    const at = localDateTime(inHours(50));
    await move.getByLabelText("Datum und Uhrzeit").fill(at);
    await move.getByRole("button", { name: "Verschieben" }).click();
    await expect.element(reason()).not.toBeInTheDocument();
    expect(changes).toEqual([
      {
        method: "PATCH",
        path: "/api/me/scheduled/a",
        body: { send_at: new Date(at).toISOString() },
      },
    ]);
  });

  it("deletes only once that is confirmed", async () => {
    await openList(scheduled({ id: "a", content: "Los" }));
    await act("Los", "Löschen").click();
    const question = page.getByRole("alertdialog", {
      name: "Geplante Nachricht löschen?",
    });
    await question.getByRole("button", { name: "Abbrechen" }).click();
    await expect.element(question).not.toBeInTheDocument();
    expect(changes).toEqual([]);
    await act("Los", "Löschen").click();
    await question.getByRole("button", { name: "Löschen" }).click();
    await expect
      .element(dialog().getByText("Keine geplanten Nachrichten."))
      .toBeVisible();
    expect(changes.map(({ method }) => method)).toEqual(["DELETE"]);
  });

  it("says when a message was sent or deleted meanwhile, and reads the list again", async () => {
    await openList(
      scheduled({ id: "a", content: "Los" }),
      scheduled({ id: "b", content: "Bleibt" }),
    );
    await expect.element(row("Los")).toBeVisible();
    rows = rows.slice(1);
    refusal = { status: 404, error: "not_found" };
    await act("Los", "Jetzt senden").click();
    await expect
      .element(
        dialog().getByText(
          "Die Nachricht wurde inzwischen gesendet oder gelöscht.",
        ),
      )
      .toBeVisible();
    await expect.element(row("Los")).not.toBeInTheDocument();
    await expect.element(row("Bleibt")).toBeVisible();
    await expect.element(dialog().getByRole("alert")).not.toBeInTheDocument();
  });

  it("keeps a message whose conversation answers 404 and says so in its row", async () => {
    await openList(scheduled({ id: "a", content: "Los" }));
    refusal = { status: 404, error: "not_found" };
    await act("Los", "Jetzt senden").click();
    await expect
      .element(row("Los").getByRole("alert"))
      .toHaveTextContent("Du hast keinen Zugriff mehr auf diese Unterhaltung.");
  });
});
