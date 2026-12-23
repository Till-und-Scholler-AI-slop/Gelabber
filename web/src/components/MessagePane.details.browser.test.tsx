// What a conversation shared (GEL-148), in the real message pane against a
// server that answers its lists page by page.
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

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(["blocked"]),
}));

import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import type { ReadState } from "../messages/readState.ts";
import type { SharedAttachment, SharedLink } from "../messages/sharedLists.ts";
import type { Message } from "../messages/types.ts";
import { DetailsTitle } from "./DetailsTitle.tsx";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

// Tailwind does not run in these tests: the utilities that make a list
// scroll inside the pane. One as tall as its rows has its end in view and
// reads on at once.
const utilities = document.createElement("style");
utilities.textContent = `
  .relative { position: relative; }
  .absolute { position: absolute; }
  .inset-0 { inset: 0; }
  .flex { display: flex; }
  .flex-col { flex-direction: column; }
  .flex-1 { flex: 1 1 0%; }
  .min-h-0 { min-height: 0; }
`;
document.head.append(utilities);

const PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
const sent = (message: string, author: string) => ({
  message_id: message,
  author: { id: author, name: author, avatar_url: null },
  created_at: "2025-11-27T08:00:00.000Z",
});
const file = (
  id: string,
  content_type: string,
  from = sent("m1", "Bea"),
  change: Partial<SharedAttachment> = {},
): SharedAttachment => ({
  ...from,
  id,
  filename: id,
  content_type,
  size: 2048,
  ...change,
});
const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "Bea", name: "Bea", avatar_url: null },
  content: "the trip",
  created_at: "2025-11-27T08:00:00.000Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  created_order: 1,
};

/** Read to its end: no notice moves what a test clicks. */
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

type Page = { rows: unknown[]; before?: string };
/** The pages of each list; `before` is the index of the next one. */
let lists: Record<"media" | "files" | "links" | "pins", Page[]>;
let failing = false;

function answer(url: URL): Response {
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "Content-Type": "application/json" },
    });
  const list = url.pathname.replace("/api/channels/c1/", "");
  if (list === "messages")
    return json({ messages: [message], has_more: false });
  if (list === "read") return json(read);
  if (list === "pins")
    return json({
      pins: lists.pins.flatMap((row) => row.rows),
      unseen: false,
    });
  if (list === "attachments" || list === "links") {
    if (failing) return json({ error: "internal", message: "No." }, 500);
    const links = list === "links";
    const kind = links ? "links" : url.searchParams.get("kind");
    const { rows, before } =
      lists[kind as "media"][Number(url.searchParams.get("before") ?? 0)]!;
    return json({ [links ? "links" : "files"]: rows, before });
  }
  return json([]);
}

beforeEach(() => {
  failing = false;
  const none = [{ rows: [] }];
  lists = { media: none, files: none, links: none, pins: none };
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
      Promise.resolve(answer(new URL(String(input), location.href))),
    ),
  );
});

afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

function show({ dm = false } = {}) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={
            <h1>
              <DetailsTitle name="eins" />
            </h1>
          }
          channelId="c1"
          channelName="eins"
          path="/servers/s1/c1"
          canSend
          canReact
          peer={
            dm ? { id: "u2", name: "blocked", avatar_url: null } : undefined
          }
        />
      </div>
    </QueryClientProvider>,
  );
}

const toggle = () => page.getByRole("button", { name: "Details", exact: true });
const panel = () => page.getByRole("region", { name: "Details" });
const tab = (name: string) => panel().getByRole("tab", { name });
const highlighted = () =>
  page
    .getByRole("log")
    .getByText("the trip")
    .element()
    .closest(".lr-message-highlight") !== null;

describe("what a conversation shared", () => {
  it("shows each list in its tab and jumps to the message", async () => {
    lists.media = [{ rows: [file("cat.png", "image/png")] }];
    lists.files = [{ rows: [file("plan.pdf", "application/pdf")] }];
    const link: SharedLink = {
      ...sent("m1", "Cem"),
      url: "https://a.example/x",
      title: "Page A",
    };
    lists.links = [
      { rows: [link, { ...sent("m1", "Cem"), url: "https://b.example/" }] },
    ];
    lists.pins = [{ rows: [{ message, pinned_at: message.created_at }] }];
    await show();
    await toggle().click();
    await expect
      .element(panel().getByRole("button", { name: "cat.png vergrößern" }))
      .toBeVisible();
    await expect.element(panel().getByText("Bea")).toBeVisible();

    await tab("Dateien").click();
    await expect
      .element(panel().getByRole("link", { name: /plan\.pdf/ }))
      .toHaveAttribute("download", "plan.pdf");

    await tab("Links").click();
    await expect
      .element(panel().getByRole("link", { name: /Page A/ }))
      .toHaveAttribute("href", "https://a.example/x");
    await expect
      .element(panel().getByRole("link", { name: "https://b.example/" }))
      .toBeVisible();

    await userEvent.keyboard("{ArrowRight}");
    await expect
      .element(tab("Angepinnt"))
      .toHaveAttribute("aria-selected", "true");
    await expect.element(panel().getByText("the trip")).toBeVisible();

    await panel().getByRole("button", { name: "Springen" }).click();
    await expect.element(panel()).not.toBeInTheDocument();
    await expect.poll(highlighted).toBe(true);

    // It opens where it was left.
    await page.getByRole("button", { name: "eins" }).click();
    await expect.element(tab("Angepinnt")).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(panel()).not.toBeInTheDocument();
    await expect
      .element(page.getByRole("button", { name: "eins" }))
      .toHaveFocus();
  });

  it("opens the viewer, through the pictures of one message", async () => {
    lists.media = [
      {
        rows: [
          file("one.png", "image/png", undefined, { preview_url: PIXEL }),
          file("two.png", "image/png", undefined, { preview_url: PIXEL }),
          file("clip.webm", "video/webm"),
          file("other.png", "image/png", sent("m2", "Cem")),
        ],
      },
    ];
    await show();
    await toggle().click();
    await panel().getByRole("button", { name: "one.png vergrößern" }).click();
    await expect
      .element(page.getByRole("dialog", { name: "Bild 1 von 2: one.png" }))
      .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await panel().getByRole("button", { name: "clip.webm öffnen" }).click();
    const viewer = page.getByRole("dialog", { name: "clip.webm" });
    await expect.element(viewer).toBeVisible();
    const video = viewer.element().querySelector("video")!;
    expect(video.controls).toBe(true);
    await viewer
      .getByRole("button", { name: "Zur Nachricht springen" })
      .click();
    await expect.element(panel()).not.toBeInTheDocument();
    await expect.poll(highlighted).toBe(true);
  });

  it("reads on at the end, past a page without entries", async () => {
    const rows = (from: number) =>
      Array.from({ length: 30 }, (_, n) =>
        file(`${from + n}.pdf`, "application/pdf", sent(`m${from + n}`, "Bea")),
      );
    lists.files = [
      { rows: rows(0), before: "1" },
      { rows: [], before: "2" },
      { rows: rows(30) },
    ];
    await show();
    await toggle().click();
    await tab("Dateien").click();
    await expect.element(panel().getByText("29.pdf")).toBeInTheDocument();
    expect(panel().getByText("30.pdf").query()).toBeNull();
    panel().getByText("29.pdf").element().scrollIntoView();
    await expect.element(panel().getByText("59.pdf")).toBeInTheDocument();
  });

  it("says that a list is empty, and reads one that failed again", async () => {
    failing = true;
    await show();
    await toggle().click();
    const alert = panel().getByRole("alert");
    await expect
      .element(alert.getByText("Die Liste konnte nicht geladen werden."))
      .toBeVisible();
    failing = false;
    await alert.getByRole("button", { name: "Erneut laden" }).click();
    await expect
      .element(
        panel().getByText("Hier wurden noch keine Bilder oder Videos geteilt."),
      )
      .toBeVisible();
  });

  it("covers spoilers until they are revealed", async () => {
    const { spoilers } = useInterfacePreferences.getState();
    onTestFinished(() => useInterfacePreferences.setState({ spoilers }));
    const hidden = { spoiler: true };
    lists.media = [{ rows: [file("end.png", "image/png", undefined, hidden)] }];
    lists.files = [
      { rows: [file("end.pdf", "application/pdf", undefined, hidden)] },
    ];
    lists.links = [
      {
        rows: [
          { ...sent("m1", "Bea"), url: "https://end.example/", ...hidden },
        ],
      },
    ];
    await show();
    await toggle().click();
    const cover = panel().getByRole("button", { name: "Spoiler anzeigen" });
    const shown = panel().getByRole("button", { name: "end.png vergrößern" });
    await expect.element(cover).toBeVisible();
    expect(shown.query()).toBeNull();
    await cover.click();
    await expect.element(shown).toBeVisible();
    for (const [name, text] of [
      ["Dateien", "end.pdf"],
      ["Links", "https://end.example/"],
    ] as const) {
      await tab(name).click();
      await expect.element(cover).toBeVisible();
      expect(panel().getByText(text).query()).toBeNull();
      await cover.click();
      await expect.element(panel().getByText(text)).toBeVisible();
    }
    useInterfacePreferences.setState({ spoilers: "always" });
    await tab("Medien").click();
    await expect.element(shown).toBeVisible();
  });

  it("folds what a blocked person shared in a server, not in their DM", async () => {
    const rude = sent("m3", "blocked");
    lists.media = [
      {
        rows: [
          file("a.png", "image/png", rude),
          file("b.png", "image/png", rude),
        ],
      },
    ];
    const screen = await show();
    await toggle().click();
    const picture = panel().getByRole("button", { name: "a.png vergrößern" });
    await expect
      .element(panel().getByText("Blockierte Nachricht", { exact: true }))
      .toBeVisible();
    expect(picture.query()).toBeNull();
    await panel().getByRole("button", { name: "Anzeigen" }).click();
    await expect.element(picture).toBeVisible();
    await screen.unmount();
    await show({ dm: true });
    await toggle().click();
    await expect.element(picture).toBeVisible();
  });

  it("fills the screen of a phone, opened from the name", async () => {
    await page.viewport(390, 700);
    onTestFinished(() => page.viewport(1280, 720));
    await show();
    await expect.element(toggle()).not.toBeInTheDocument();
    const name = page.getByRole("button", { name: "eins" });
    await name.click();
    await expect.element(tab("Medien")).toBeVisible();
    await expect.element(page.getByRole("banner")).not.toBeInTheDocument();
    await expect
      .element(page.getByRole("combobox", { name: "Nachricht an #eins" }))
      .not.toBeInTheDocument();
    await panel().getByRole("button", { name: "Zurück zum Chat" }).click();
    await expect.element(name).toHaveFocus();
  });
});
