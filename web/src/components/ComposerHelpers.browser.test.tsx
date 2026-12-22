// The composer's helpers in the real message pane (GEL-340): who the mention
// list shows, the question before an @everyone, and the text commands.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const blocked = vi.hoisted(() => ({ ids: new Set<string>() }));
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => blocked.ids,
}));

import { useSession } from "../auth/store.ts";
import type { MentionMember } from "../messages/mentions.ts";
import { resetPendingMessages } from "../messages/pending.ts";
import type { Message } from "../messages/types.ts";
import type { ServerEmoji } from "../servers/types.ts";
import { usePresenceStore } from "../ws/live.ts";
import { MessagePane } from "./MessagePane.tsx";
import { ServerEmojiContext } from "./serverEmojiContext.ts";
import { useToasts } from "./toasts.ts";
import "../index.css";
import "./chat.css";

const ada = {
  id: "u1",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  locale: "de" as const,
};
let revision = 0;
function message(
  id: string,
  author: "u1" | "u2",
  content: string,
  more: Partial<Message> = {},
): Message {
  revision += 1;
  return {
    id,
    channel_id: "c1",
    author: {
      id: author,
      name: author === "u1" ? "Ada" : "Bea",
      avatar_url: null,
    },
    content,
    created_at: `2026-11-27T08:00:0${revision % 10}.000Z`,
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    revision,
    ...more,
  };
}

let history: Message[];
/** The server does not answer this method. */
let held: string | null;
/** The server refuses a change. */
let refuses: boolean;
/** The changes the server was asked for. */
let requests: { method: string; path: string; content?: string }[];

beforeEach(() => {
  revision = 0;
  requests = [];
  history = [];
  held = null;
  refuses = false;
  blocked.ids = new Set();
  useSession.setState({ status: "authenticated", user: ada });
  useToasts.setState({ toasts: [] });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), location.href);
      const method = init.method ?? "GET";
      let body: unknown = [];
      if (pathname === "/api/channels/c1/messages" && method === "GET")
        body = { messages: history, has_more: false };
      else if (method !== "GET" && !pathname.includes("/read")) {
        const { content } = JSON.parse(String(init.body ?? "{}")) as {
          content?: string;
        };
        if (method === held) return new Promise(() => {});
        requests.push({ method, path: decodeURIComponent(pathname), content });
        if (refuses)
          return Promise.resolve(
            new Response(JSON.stringify({ code: "internal" }), { status: 503 }),
          );
        const id = pathname.split("/")[3];
        const known = history.find((row) => row.id === id);
        body = {
          ...(known ?? message("sent", "u1", "")),
          content: content ?? known?.content,
          revision: 100,
        };
      }
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  resetPendingMessages();
  usePresenceStore.setState({ byServer: {} });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

let client: QueryClient;
let channels = 0;

/** A channel's pane with the keyboard in its composer. */
async function pane({
  members = [],
  canMentionEveryone = true,
  canReact = true,
  serverEmoji = [],
}: {
  members?: MentionMember[];
  canMentionEveryone?: boolean;
  canReact?: boolean;
  serverEmoji?: ServerEmoji[];
} = {}) {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  channels += 1;
  await render(
    <QueryClientProvider client={client}>
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <ServerEmojiContext.Provider value={serverEmoji}>
          <MessagePane
            key={channels}
            title={<h1>planung</h1>}
            channelId="c1"
            channelName="planung"
            path="/s/s1/c/c1"
            canSend
            canSendFiles
            canReact={canReact}
            canMentionEveryone={canMentionEveryone}
            members={members}
            notify={{
              scope: "channel",
              id: "c1",
              name: "#planung",
              serverId: "s1",
            }}
          />
        </ServerEmojiContext.Provider>
      </div>
    </QueryClientProvider>,
  );
  for (const { content } of history)
    if (content && !content.includes("<:"))
      await expect.element(page.getByText(content)).toBeVisible();
  const field = page.getByRole("combobox", { name: "Nachricht an #planung" });
  await userEvent.fill(field, "");
  return field;
}

const notices = () => useToasts.getState().toasts.map((t) => t.message);

describe("the mention list", () => {
  it("shows a picture beside each person, and the username where two share a name", async () => {
    const picture =
      "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
    await pane({
      members: [
        { id: "u1", name: "Ada", username: "ada", avatar_url: null },
        { id: "u2", name: "Lena", username: "lena", avatar_url: picture },
        { id: "u3", name: "Lena", username: "lena.b", avatar_url: null },
        { id: "u4", name: "Lenard", username: "lenard", avatar_url: null },
      ],
    });
    await userEvent.keyboard("@le");
    const list = page.getByRole("listbox", { name: "Erwähnen" });
    await expect.element(list).toBeVisible();
    const rows = list.getByRole("option").elements();
    expect(rows.map((row) => row.querySelector("small")?.textContent)).toEqual([
      "@lena",
      "@lena.b",
      undefined,
    ]);
    // A linked picture is drawn into a canvas (Avatar.tsx, GEL-330).
    expect(rows[0].querySelector(".gel-avatar canvas")).not.toBeNull();
    expect(rows[1].querySelector(".gel-avatar")?.textContent).toBe("L");
    // A row keeps the height the list's limit counts on.
    expect(rows.map((row) => row.getBoundingClientRect().height)).toEqual([
      33, 33, 33,
    ]);
  });
});

describe("@everyone in a large server", () => {
  const crowd = (count: number): MentionMember[] =>
    Array.from({ length: count }, (_, n) => ({
      id: `u${n + 1}`,
      name: `P${n}`,
    }));
  const question = () => page.getByText("Das benachrichtigt 25 Personen.");

  it("asks first, and Enter on the bar sends", async () => {
    const field = await pane({ members: crowd(26) });
    await userEvent.keyboard("Hallo @everyone {Enter}");
    await expect.element(question()).toBeVisible();
    expect(requests).toEqual([]);
    await expect.element(field).toHaveValue("Hallo @everyone ");
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => requests).toHaveLength(1);
    expect(requests[0].content).toBe("Hallo @everyone");
    expect(question().query()).toBeNull();
    await expect.element(field).toHaveValue("");
    await expect.element(field).toHaveFocus();
  });

  it("goes back to the text with “Bearbeiten” and Escape, and asks again", async () => {
    const field = await pane({ members: crowd(26) });
    await userEvent.keyboard("@everyone {Enter}");
    await page.getByRole("button", { name: "Bearbeiten" }).click();
    expect(question().query()).toBeNull();
    await expect.element(field).toHaveFocus();
    await userEvent.keyboard("da?{Enter}");
    await expect.element(question()).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(question().query()).toBeNull();
    await expect.element(field).toHaveValue("@everyone da?");
    // Writing on drops the question too.
    await userEvent.keyboard("{Enter}");
    await expect.element(question()).toBeVisible();
    await userEvent.fill(field, "doch nicht");
    expect(question().query()).toBeNull();
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => requests).toHaveLength(1);
    expect(requests[0].content).toBe("doch nicht");
  });

  it("asks again only on Enter, not once the old text is back", async () => {
    const field = await pane({ members: crowd(26) });
    await userEvent.keyboard("@everyone {Enter}");
    await expect.element(question()).toBeVisible();
    (field.element() as HTMLTextAreaElement).focus();
    await userEvent.keyboard("x{Backspace}");
    await expect.element(field).toHaveValue("@everyone ");
    await expect.element(field).toHaveFocus();
    await userEvent.keyboard("um 12");
    await expect.element(field).toHaveValue("@everyone um 12");
    expect(question().query()).toBeNull();
    expect(requests).toEqual([]);
  });

  it("is not answered by the Enter that asked, held down", async () => {
    await pane({ members: crowd(26) });
    await userEvent.keyboard("@everyone ");
    await userEvent.keyboard("{Enter>5/}");
    await expect.element(question()).toBeVisible();
    expect(requests).toEqual([]);
  });

  it("counts for @here who is online", async () => {
    usePresenceStore.setState({
      byServer: { s1: { u1: "o", u2: "o", u3: "i" } },
    });
    await pane({ members: crowd(26) });
    await userEvent.keyboard("@here {Enter}");
    await expect
      .element(page.getByText("Das benachrichtigt 2 Personen."))
      .toBeVisible();
  });

  it.each([
    ["with 25 members", { members: crowd(25) }],
    [
      "from someone who may not use it",
      { members: crowd(26), canMentionEveryone: false },
    ],
  ])("sends at once %s", async (_, props) => {
    await pane(props);
    await userEvent.keyboard("@everyone {Enter}");
    await expect.poll(() => requests).toHaveLength(1);
    expect(requests[0].content).toBe("@everyone");
  });
});

describe("s/old/new", () => {
  it("edits my last message and sends nothing", async () => {
    history = [
      message("m1", "u1", "helo alle"),
      message("m2", "u1", "helo helo"),
      message("m3", "u2", "helo zurück"),
    ];
    const field = await pane();
    await userEvent.keyboard("s/helo/hallo{Enter}");
    await expect.element(page.getByText("hallo helo")).toBeVisible();
    expect(requests).toEqual([
      { method: "PATCH", path: "/api/messages/m2", content: "hallo helo" },
    ]);
    await expect.element(field).toHaveValue("");
  });

  it.each([
    [
      "the text is not in it",
      "s/Helo/hallo",
      "Nichts geändert: Dieser Text steht nicht in deiner letzten Nachricht.",
    ],
    [
      "nothing would be left",
      "s/helo/",
      "Nichts geändert: Die Nachricht wäre danach leer.",
    ],
  ])("keeps the draft and says so where %s", async (_, draft, notice) => {
    history = [message("m1", "u1", "helo")];
    const field = await pane();
    await userEvent.keyboard(`${draft}{Enter}`);
    await expect.poll(notices).toEqual([notice]);
    await expect.element(field).toHaveValue(draft);
    expect(requests).toEqual([]);
  });

  it("says so where no message of mine is loaded", async () => {
    history = [message("m1", "u2", "helo")];
    await pane();
    await userEvent.keyboard("s/helo/hallo{Enter}");
    await expect
      .poll(notices)
      .toEqual([
        "Nichts geändert: In den geladenen Nachrichten ist keine von dir.",
      ]);
    expect(requests).toEqual([]);
  });

  it("opens the editor with its result when the server refuses it", async () => {
    history = [message("m1", "u1", "helo")];
    refuses = true;
    const field = await pane();
    await userEvent.keyboard("s/helo/hallo{Enter}");
    await expect
      .element(page.getByRole("button", { name: "Speichern" }))
      .toBeVisible();
    expect(
      [...document.querySelectorAll("textarea")].map(({ value }) => value),
    ).toContain("hallo");
    await expect.element(field).toHaveFocus();
  });

  it("does not reach past my last message while that is unsent", async () => {
    history = [message("m1", "u1", "helo")];
    await pane();
    held = "POST";
    await userEvent.keyboard("helo wieder{Enter}");
    await expect.element(page.getByText("helo wieder")).toBeVisible();
    await userEvent.keyboard("s/helo/hallo{Enter}");
    await expect
      .poll(notices)
      .toEqual(["Die letzte Nachricht ist noch nicht gesendet."]);
    expect(requests).toEqual([]);
  });
});

describe("+ and an emoji", () => {
  it("reacts to the newest message, by name too, and sends nothing", async () => {
    history = [message("m1", "u1", "eins"), message("m2", "u2", "zwei")];
    const field = await pane();
    await userEvent.keyboard("+:smile:{Enter}");
    await expect.poll(() => requests).toHaveLength(1);
    expect(requests[0]).toMatchObject({
      method: "PUT",
      path: "/api/messages/m2/reactions/😄",
    });
    await expect.element(field).toHaveValue("");
  });

  it("leaves my reaction, and skips who I block", async () => {
    blocked.ids = new Set(["u2"]);
    history = [
      message("m1", "u1", "eins", {
        reactions: [{ emoji: "👍", user_ids: ["u1"] }],
      }),
      message("m2", "u2", ""),
    ];
    const field = await pane();
    await userEvent.fill(field, "+👍");
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("");
    expect(requests).toEqual([]);
    await userEvent.fill(field, "+🎉");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => requests.map(({ path }) => path))
      .toEqual(["/api/messages/m1/reactions/🎉"]);
  });

  it("gives the reaction again that I am just taking back", async () => {
    history = [
      message("m1", "u2", "eins", {
        reactions: [{ emoji: "👍", user_ids: ["u1"] }],
      }),
    ];
    const field = await pane();
    held = "DELETE";
    await page.getByRole("button", { name: /👍.*1/ }).click();
    await userEvent.fill(field, "+👍");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => requests.map(({ method }) => method))
      .toEqual(["PUT"]);
  });

  it("says so where I may not react", async () => {
    history = [message("m1", "u2", "eins")];
    const field = await pane({ canReact: false });
    await userEvent.fill(field, "+👍");
    await userEvent.keyboard("{Enter}");
    await expect.poll(notices).toEqual(["Du kannst hier nicht reagieren."]);
    await expect.element(field).toHaveValue("+👍");
    expect(requests).toEqual([]);
  });
});

describe("a server's own emoji in a text command (GEL-349)", () => {
  // Renamed from "party", which the messages still hold.
  const id = "0190f7a2-0000-7000-8000-0000000000e1";
  const serverEmoji = [
    {
      id,
      name: "fest",
      url: "data:,",
      uploader_id: null,
      created_at: "2026-12-19T10:00:00Z",
    },
  ];

  it("reacts by its name, as the reaction that is there", async () => {
    history = [
      message("m1", "u2", "eins", {
        reactions: [{ emoji: `<:party:${id}>`, user_ids: ["u2"] }],
      }),
    ];
    const field = await pane({ serverEmoji });
    await userEvent.fill(field, "+:fest:");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => requests.map(({ path }) => path))
      .toEqual([`/api/messages/m1/reactions/<:party:${id}>`]);
    await expect.element(field).toHaveValue("");
  });

  it("is replaced by its name", async () => {
    history = [message("m1", "u1", `bis <:party:${id}>`)];
    const field = await pane({ serverEmoji });
    await userEvent.fill(field, "s/:fest:/dann");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => requests.map(({ content }) => content))
      .toEqual(["bis dann"]);
  });

  it("stays its name in the editor when the server refuses the edit", async () => {
    history = [message("m1", "u1", `helo <:party:${id}>`)];
    refuses = true;
    const field = await pane({ serverEmoji });
    await userEvent.fill(field, "s/helo/hallo");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() =>
        [...document.querySelectorAll("textarea")].map(({ value }) => value),
      )
      .toContain("hallo :fest:");
  });
});
