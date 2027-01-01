// What a conversation shared (GEL-148), in the real message pane against a
// server that answers its lists page by page.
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

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(["blocked"]),
}));

import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import type { SharedAttachment, SharedLink } from "../messages/sharedLists.ts";
import type { Message } from "../messages/types.ts";
import { ConversationName } from "./ConversationName.tsx";
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";
import { fakeRead } from "../messages/readState.testing.ts";
import { renderMessagePane } from "./messagePane.testing.tsx";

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

const read = fakeRead();

type Page = { rows: unknown[]; before?: string };
/** The pages of each list; `before` is the index of the next one. */
let lists: Record<"media" | "files" | "links" | "pins", Page[]>;
let failing = false;

function answer(url: URL): Response {
  const json = (body: unknown, status = 200) => Response.json(body, { status });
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
  signIn("u1", "Ada");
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
  return renderMessagePane({
    title: (
      <h1>
        <ConversationName name="eins" />
      </h1>
    ),
    channelName: "eins",
    path: "/servers/s1/c1",
    peer: dm ? { id: "u2", name: "blocked", avatar_url: null } : undefined,
  });
}

const toggle = () => page.getByRole("button", { name: "Suche", exact: true });
const panel = () => page.getByRole("complementary", { name: "Suche" });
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
    await tab("Medien").click();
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

    await userEvent.keyboard("{Home}{ArrowRight}");
    await expect
      .element(tab("Angepinnt"))
      .toHaveAttribute("aria-selected", "true");
    await panel()
      .getByRole("button", { name: /the trip/ })
      .click();
    await expect.poll(highlighted).toBe(true);
  });

  it("shows some of everything first, each part with the way to all of it", async () => {
    lists.media = [
      {
        rows: Array.from({ length: 7 }, (_, n) =>
          file(`${n}.png`, "image/png", sent(`m${n}`, "Bea")),
        ),
      },
    ];
    lists.pins = [{ rows: [{ message, pinned_at: message.created_at }] }];
    await show();
    await toggle().click();
    const media = panel().getByRole("region", { name: "Medien" });
    await expect.element(media.getByRole("listitem")).toHaveLength(6);
    await expect
      .element(
        panel()
          .getByRole("region", { name: "Angepinnt" })
          .getByRole("button", { name: /the trip/ }),
      )
      .toBeVisible();
    expect(panel().getByRole("region", { name: "Links" }).query()).toBeNull();
    await media.getByRole("button", { name: "Alle zeigen: Medien" }).click();
    await expect
      .element(tab("Medien"))
      .toHaveAttribute("aria-selected", "true");
    await expect
      .element(panel().getByRole("tabpanel").getByRole("listitem"))
      .toHaveLength(7);
    await userEvent.keyboard("{Escape}");
    await expect.element(panel()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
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
    await expect.element(viewer).not.toBeInTheDocument();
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
    await tab("Medien").click();
    const alert = panel().getByRole("alert");
    await expect.element(alert.getByText("Liste nicht geladen.")).toBeVisible();
    failing = false;
    await alert.getByRole("button", { name: "Erneut laden" }).click();
    await expect
      .element(panel().getByText("Noch keine Bilder oder Videos."))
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
    await tab("Medien").click();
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
    await tab("Medien").click();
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
    await tab("Medien").click();
    await expect.element(picture).toBeVisible();
  });

  it("fills the screen of a phone", async () => {
    await page.viewport(390, 700);
    onTestFinished(() => page.viewport(1280, 720));
    await show();
    await toggle().click();
    await expect.element(tab("Alles")).toBeVisible();
    await expect.element(page.getByRole("banner")).not.toBeInTheDocument();
    await expect
      .element(page.getByRole("combobox", { name: "Nachricht an #eins" }))
      .not.toBeInTheDocument();
    await panel().getByRole("button", { name: "Zurück", exact: true }).click();
    await expect.element(toggle()).toHaveFocus();
  });
});
