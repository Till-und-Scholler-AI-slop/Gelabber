import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const media = vi.hoisted(() => ({ video: "" }));
vi.mock("../messages/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/api.ts")>()),
  attachmentUrl: () => media.video,
}));
vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

// The app's tokens and sheets: the full view is measured as the app draws it.
import "../theme/startup.ts";
import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { applyMessageDeleted } from "../messages/queries.ts";
import { ModeratesHere } from "../messages/spoilers.ts";
import type { Attachment } from "../messages/types.ts";
import { builtinTheme } from "../theme/presets.ts";
import { forgetThemePreview, useThemePreview } from "../theme/preview.ts";
import { AttachmentList, SmallAttachments } from "./Attachments.tsx";
import { MessagePane } from "./MessagePane.tsx";
import { OpenViewer } from "./openViewer.ts";
import { setPlaybackSpeed } from "./playbackSpeed.ts";
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";

// A file of any type may be a program, so the end of its name must show
// however long it is (GEL-305).
it("shows a long file name whole, with its extension", async () => {
  const filename = `${"Rechnung".repeat(20)}.pdf.exe`;
  await render(
    <div style={{ width: 300 }}>
      <AttachmentList
        attachments={[
          {
            id: "x",
            filename,
            content_type: "application/octet-stream",
            size: 2048,
          },
        ]}
      />
    </div>,
  );
  const name = page.getByText(filename);
  await expect.element(name).toBeVisible();
  const element = name.element();
  expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
  const row = page.getByRole("link").element().getBoundingClientRect();
  expect(row.width).toBeLessThanOrEqual(300);
  const size = page.getByText("2 KB").element().getBoundingClientRect();
  expect(size.right).toBeLessThanOrEqual(row.right);
});

// GEL-307: the bar of a file that is no picture ran across the whole pane.
it.each([
  ["a file", "application/pdf", ".lr-attachment-file"],
  ["a text file", "text/plain", ".lr-attachment-file"],
  ["a video", "video/mp4", ".lr-attachment-file"],
  ["a sound", "audio/mpeg", ".lr-attachment-file"],
])(
  "draws the upload's progress at the bottom of %s",
  async (_name, content_type, box) => {
    const { container } = await render(
      <div style={{ position: "relative", width: 600, height: 400 }}>
        <AttachmentList
          attachments={[
            {
              id: "tmp:x",
              filename: "protokoll",
              content_type,
              size: 2048,
              upload: "uploading",
              progress: 0.4,
            },
          ]}
        />
      </div>,
    );
    await expect
      .element(page.getByText("Wird hochgeladen … 40 %"))
      .toBeVisible();
    const file = container.querySelector(box)!.getBoundingClientRect();
    const bar = container.querySelector(".lr-attachment-progress")!;
    await Promise.all(bar.getAnimations().map(({ finished }) => finished));
    const drawn = bar.getBoundingClientRect();
    // At the bottom edge, give or take the box's border.
    expect(Math.abs(drawn.left - file.left)).toBeLessThanOrEqual(1);
    expect(Math.abs(file.bottom - drawn.bottom)).toBeLessThanOrEqual(1);
    expect(drawn.height).toBe(3);
    expect(drawn.width / file.width).toBeCloseTo(0.4, 1);
    // Clipped to the box's round corners.
    const clip = bar.closest("a")!;
    expect(getComputedStyle(clip).overflow).toBe("hidden");
  },
);

// GEL-141: beside a search hit the grid shrank to nothing.
it("shows a search hit's pictures as small thumbnails", async () => {
  const picture = {
    content_type: "image/png",
    size: 2048,
    width: 1200,
    height: 900,
    preview_url:
      "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==",
  };
  await render(
    <div className="lr-search-files" style={{ width: 600 }}>
      <SmallAttachments
        attachments={[
          { id: "a", filename: "kuchen.png", ...picture },
          { id: "b", filename: "pizza.png", ...picture },
        ]}
      />
    </div>,
  );
  for (const name of ["kuchen.png", "pizza.png"]) {
    const thumbnail = page.getByRole("link", { name: `${name} vergrößern` });
    await expect.element(thumbnail).toBeVisible();
    const { width, height } = thumbnail.element().getBoundingClientRect();
    expect(width).toBeGreaterThan(80);
    expect(width).toBeLessThan(110);
    expect(height).toBeGreaterThan(80);
  }
});

describe("a text file (GEL-128)", () => {
  /** What the server has, by attachment id; an unknown one is a 404. */
  let stored: Record<string, string>;
  let asked: string[];
  let history: unknown[];
  let client: QueryClient;

  beforeEach(() => {
    stored = {};
    asked = [];
    history = [];
    client = new QueryClient();
    vi.stubGlobal("fetch", (input: RequestInfo | URL) => {
      const { pathname } = new URL(String(input), location.href);
      const id = /^\/api\/attachments\/(\w+)$/.exec(pathname)?.[1];
      if (id) {
        asked.push(id);
        const body = stored[id];
        return Promise.resolve(
          new Response(body, { status: body === undefined ? 404 : 200 }),
        );
      }
      return Promise.resolve(
        Response.json(
          pathname === "/api/channels/c1/messages"
            ? { messages: history, has_more: false }
            : [],
        ),
      );
    });
  });
  afterEach(() => {
    useSession.setState({ status: "unknown", user: null });
    vi.unstubAllGlobals();
  });

  const textFile = (
    id: string,
    filename: string,
    content_type = "text/plain",
  ): Attachment => ({ id, filename, content_type, size: 2048 });
  const numbered = (count: number) =>
    Array.from({ length: count }, (_, n) => `Zeile ${n + 1}`).join("\n");
  const withClient = (content: ReactNode) => (
    <QueryClientProvider client={client}>{content}</QueryClientProvider>
  );
  const message = (attachments: Attachment[], id = "m1") => ({
    id,
    channel_id: "c1",
    author: { id: "u2", name: "Bea", avatar_url: null },
    content: "Die Liste",
    created_at: "2026-11-27T08:00:00.000Z",
    edited_at: null,
    attachments,
    reactions: [],
    mentions: [],
    mention_everyone: false,
    revision: 1,
  });
  const pane = (channelId = "c1") =>
    withClient(
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId={channelId}
          channelName="planung"
          path={`/s/s1/c/${channelId}`}
          canSend
          canReact
        />
      </div>,
    );
  const openPane = (file: Attachment, ...more: unknown[]) => {
    signIn("u1", "Ada");
    history = [message([file]), ...more];
    return render(pane());
  };

  const button = (name: string) =>
    page.getByRole("button", { name, exact: true });
  const card = () => document.querySelector(".lr-attachment-text")!;
  const shownText = () => card().querySelector("pre")?.textContent;
  const dialog = () => page.getByRole("dialog");
  const dialogLines = () =>
    [...document.querySelectorAll("dialog .lr-text-line")] as HTMLElement[];

  it("shows its first lines unasked, and up to 100 expanded", async () => {
    stored.liste = numbered(120);
    await render(
      withClient(<AttachmentList attachments={[textFile("liste", "a.txt")]} />),
    );
    const reserved = card().getBoundingClientRect().height;
    await expect.element(page.getByText("112 weitere Zeilen")).toBeVisible();
    expect(shownText()).toBe(numbered(8));
    expect(card().getBoundingClientRect().height).toBe(reserved);

    await button("Ausklappen: a.txt").click();
    expect(shownText()).toBe(numbered(100));
    await expect.element(page.getByText("20 weitere Zeilen")).toBeVisible();
    // No second scrollbar in the list.
    const pre = card().querySelector("pre")!;
    expect(pre.scrollHeight).toBe(pre.clientHeight);

    await button("Einklappen: a.txt").click();
    expect(shownText()).toBe(numbered(8));
  });

  it("shows a theme to try on, as high as the file it was (GEL-224)", async () => {
    stored.nord = JSON.stringify(builtinTheme("nord"));
    await render(
      withClient(
        <AttachmentList
          attachments={[
            textFile("nord", "Nord.gelabber-theme.json", "application/json"),
          ]}
        />,
      ),
    );
    const reserved = card().getBoundingClientRect().height;
    const theme = page.getByRole("group", { name: "Theme „Nord“" });
    await expect.element(theme).toBeVisible();
    expect(theme.element().getBoundingClientRect().height).toBe(reserved);
    await button("Vorschau").click();
    expect(useThemePreview.getState().preview).toMatchObject({
      kind: "file",
      theme: { name: "Nord" },
    });
    forgetThemePreview();
  });

  it("offers nothing to expand where every line is shown", async () => {
    stored.kurz = "eins\nzwei\n";
    await render(
      withClient(<AttachmentList attachments={[textFile("kurz", "a.txt")]} />),
    );
    await expect.element(button("Öffnen: a.txt")).toBeVisible();
    await expect.element(button("Ausklappen: a.txt")).not.toBeInTheDocument();
    await expect
      .element(page.getByText(/weitere Zeile/))
      .not.toBeInTheDocument();
  });

  it("loads once it is in view", async () => {
    stored.oben = stored.unten = numbered(3);
    const { container } = await render(
      withClient(
        <div style={{ height: 300, overflow: "auto" }}>
          <AttachmentList attachments={[textFile("oben", "oben.txt")]} />
          <div style={{ height: 2000 }} />
          <AttachmentList attachments={[textFile("unten", "unten.txt")]} />
        </div>,
      ),
    );
    await expect.element(button("Öffnen: oben.txt")).toBeVisible();
    expect(asked).toEqual(["oben"]);
    container.firstElementChild!.scrollTop = 2000;
    await expect.element(button("Öffnen: unten.txt")).toBeVisible();
    expect(asked).toEqual(["oben", "unten"]);
  });

  it("offers the file where the preview cannot load", async () => {
    await render(
      withClient(<AttachmentList attachments={[textFile("weg", "a.txt")]} />),
    );
    await expect
      .element(page.getByText(/Vorschau nicht verfügbar/))
      .toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Herunterladen" }))
      .toHaveAttribute("href", "/api/attachments/weg?download=1");
    await expect.element(button("Öffnen: a.txt")).not.toBeInTheDocument();
    expect(asked).toEqual(["weg"]);
  });

  it("colours source by its extension", async () => {
    stored.code = "let zahl = 1;";
    await render(
      withClient(<AttachmentList attachments={[textFile("code", "A.RS")]} />),
    );
    const keyword = page.getByText("let", { exact: true });
    await expect.element(keyword).toBeVisible();
    expect(keyword.element().className).toBe("lr-code-keyword");
  });

  it("opens whole, with numbered lines that copy without numbers", async () => {
    const text = `${numbered(60)}\n\n${"wort ".repeat(400)}\n${numbered(60)}`;
    stored.lang = text;
    await openPane(textFile("lang", "lang.txt"));
    await button("Öffnen: lang.txt").click();
    await expect.element(dialog()).toHaveAccessibleName("lang.txt");
    const lines = dialogLines();
    expect(lines).toHaveLength(122);
    const selection = getSelection()!;
    selection.selectAllChildren(document.querySelector("dialog pre")!);
    expect(selection.toString().trimEnd()).toBe(text);

    // Wrapped, until the switch is turned off: then the text scrolls
    // sideways too and each line is one line high.
    const region = page.getByRole("group", { name: "lang.txt" }).element();
    const long = lines[61]!;
    expect(region.scrollWidth).toBe(region.clientWidth);
    expect(long.offsetHeight).toBeGreaterThan(2 * lines[0]!.offsetHeight);
    await page.getByRole("switch", { name: "Zeilenumbruch" }).click();
    expect(region.scrollWidth).toBeGreaterThan(region.clientWidth);
    expect(long.offsetHeight).toBe(lines[0]!.offsetHeight);
    // It scrolls by itself, inside a dialog that fits the window.
    expect(region.scrollHeight).toBeGreaterThan(region.clientHeight);
    expect(
      dialog().element().getBoundingClientRect().bottom,
    ).toBeLessThanOrEqual(innerHeight);

    await userEvent.keyboard("{Escape}");
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect.element(button("Öffnen: lang.txt")).toHaveFocus();
  });

  it("keeps a long word beside its number", async () => {
    stored.min = "x".repeat(5000);
    await openPane(textFile("min", "a.txt"));
    await button("Öffnen: a.txt").click();
    await expect.element(dialog()).toBeVisible();
    const [line] = dialogLines();
    const range = document.createRange();
    range.setStart(line!.firstChild!, 0);
    range.setEnd(line!.firstChild!, 1);
    expect(range.getBoundingClientRect().top).toBeLessThan(
      line!.getBoundingClientRect().top + 18,
    );
  });

  it("shows Markdown as source first, and rendered on demand", async () => {
    stored.md = "# Titel\n\nEin **Wort**";
    await openPane(textFile("md", "lies.md", "text/markdown"));
    await button("Öffnen: lies.md").click();
    const rendered = page.getByRole("radio", { name: "Formatiert" });
    await expect.element(rendered).not.toBeChecked();
    expect(dialogLines()).toHaveLength(3);
    await rendered.click();
    await expect
      .element(dialog().getByRole("heading", { name: "Titel" }))
      .toBeVisible();
    expect(document.querySelector("dialog strong")!.textContent).toBe("Wort");
    await page.getByRole("radio", { name: "Quelltext" }).click();
    expect(dialogLines()).toHaveLength(3);
  });

  it("stays where it is as it expands at the end of the list", async () => {
    stored.liste = numbered(120);
    await openPane(textFile("liste", "a.txt"));
    const list = page.getByRole("log").element() as HTMLElement;
    const top = () => Math.round(card().getBoundingClientRect().top);
    const atEnd = () =>
      list.scrollHeight - list.scrollTop - list.clientHeight < 1;
    const collapse = button("Einklappen: a.txt");
    await expect.element(button("Ausklappen: a.txt")).toBeVisible();
    // Higher than the list, so that it stands at an end.
    Object.assign(list.style, { height: "200px", overflowY: "auto" });
    await expect.poll(() => list.scrollTop).toBeGreaterThan(0);
    await expect.poll(atEnd).toBe(true);
    const before = top();
    const height = list.scrollHeight;

    await button("Ausklappen: a.txt").click();
    await expect.poll(() => list.scrollHeight).toBeGreaterThan(1800);
    await expect.poll(atEnd).toBe(false);
    expect(top()).toBe(before);

    // From the keyboard, with the button far below what shows.
    (collapse.element() as HTMLElement).focus({ preventScroll: true });
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => list.scrollHeight).toBe(height);
    await expect.poll(atEnd).toBe(true);
    expect(top()).toBe(before);
  });

  it("gives the focus to the list when its message is gone", async () => {
    stored.liste = numbered(3);
    await openPane(textFile("liste", "a.txt"), message([], "m2"));
    await button("Öffnen: a.txt").click();
    await expect.element(dialog()).toBeVisible();
    applyMessageDeleted(client, "u1", scopeGeneration(), "c1", "m1");
    await expect.element(dialog()).not.toBeInTheDocument();
    expect(document.activeElement?.className).toContain("lr-message-row");
  });

  it("closes with its message and with the channel", async () => {
    stored.liste = numbered(3);
    const { rerender } = await openPane(textFile("liste", "a.txt"));
    await button("Öffnen: a.txt").click();
    await expect.element(dialog()).toBeVisible();
    await rerender(pane("c2"));
    await expect.element(dialog()).not.toBeInTheDocument();

    await rerender(pane());
    await button("Öffnen: a.txt").click();
    await expect.element(dialog()).toBeVisible();
    applyMessageDeleted(client, "u1", scopeGeneration(), "c1", "m1");
    await expect.element(dialog()).not.toBeInTheDocument();
  });
});

/** Makes the video every player here plays. */
async function recordClip() {
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d")!;
  const recorder = new MediaRecorder(canvas.captureStream(), {
    mimeType: "video/webm",
  });
  const recorded = new Promise<Blob>((resolve) => {
    recorder.ondataavailable = ({ data }) => {
      if (data.size === 0) return;
      resolve(data);
      recorder.stop();
    };
  });
  recorder.start(50);
  // It records only what changes: draw until it has something.
  let frame = 0;
  const draw = () => {
    if (recorder.state === "inactive") return;
    context.fillStyle = frame++ % 2 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    requestAnimationFrame(draw);
  };
  draw();
  media.video = URL.createObjectURL(await recorded);
}

describe("the speed of a video (GEL-128)", () => {
  beforeAll(recordClip);
  afterEach(() => setPlaybackSpeed(1));

  const clip = (id: string): Attachment => ({
    id,
    filename: `${id}.webm`,
    content_type: "video/webm",
    size: 2048,
  });
  const video = (id: string) =>
    document.querySelector<HTMLVideoElement>(`video[aria-label="${id}.webm"]`)!;
  const speed = (name: string) =>
    page.getByRole("button", { name: `Wiedergabegeschwindigkeit: ${name}` });

  it("is chosen in a menu and holds for every video after", async () => {
    const { rerender } = await render(
      <AttachmentList attachments={[clip("eins")]} />,
    );
    expect(video("eins").playbackRate).toBe(1);
    await speed("1×").click();
    const choices = page.getByRole("menuitemradio");
    expect(choices.elements().map(({ textContent }) => textContent)).toEqual([
      "0,5×",
      "0,75×",
      "1×",
      "1,25×",
      "1,5×",
      "2×",
    ]);
    await choices.getByText("1,25×").click();
    await expect.element(speed("1,25×")).toHaveTextContent("1,25×");
    expect(video("eins").playbackRate).toBe(1.25);

    await rerender(
      <AttachmentList attachments={[clip("eins"), clip("zwei")]} />,
    );
    expect(video("zwei").playbackRate).toBe(1.25);
    // A fresh link for an expired one starts the player over.
    video("zwei").load();
    expect(video("zwei").playbackRate).toBe(1.25);
  });

  it("follows the browser's own menu", async () => {
    await render(<AttachmentList attachments={[clip("eins"), clip("zwei")]} />);
    video("eins").playbackRate = 1.5;
    await expect.poll(() => video("zwei").playbackRate).toBe(1.5);
    await expect.element(speed("1,5×").nth(1)).toBeVisible();
    // A speed that is no choice here stays with its video.
    video("eins").playbackRate = 1.75;
    await expect.element(speed("1,75×")).toBeVisible();
    expect(video("zwei").playbackRate).toBe(1.5);
    await speed("1,75×").click();
    await page.getByRole("menuitemradio", { name: "1,5×" }).click();
    expect(video("eins").playbackRate).toBe(1.5);
  });

  it("is not offered for a sound", async () => {
    await render(
      <AttachmentList
        attachments={[{ ...clip("ton"), content_type: "audio/webm" }]}
      />,
    );
    expect(document.querySelector("audio")).not.toBeNull();
    await expect
      .element(page.getByRole("button", { name: /Wiedergabegeschwindigkeit/ }))
      .not.toBeInTheDocument();
  });
});

describe("a video off screen (GEL-1023)", () => {
  beforeAll(recordClip);
  const video = (id: string) =>
    document.querySelector<HTMLVideoElement>(`video[aria-label="${id}.webm"]`)!;
  /** Two videos in a list 300 px high, the second far below. */
  async function open() {
    const list = (id: string) => (
      <AttachmentList
        attachments={[
          {
            id,
            filename: `${id}.webm`,
            content_type: "video/webm",
            size: 2048,
          },
        ]}
      />
    );
    const { container } = await render(
      <div style={{ height: 300, overflow: "auto" }}>
        {list("oben")}
        <div style={{ height: 2000 }} />
        {list("unten")}
      </div>,
    );
    await expect
      .poll(() => video("oben").readyState)
      .toBeGreaterThanOrEqual(HTMLMediaElement.HAVE_CURRENT_DATA);
    return container.firstElementChild!;
  }

  it("loads its first picture shortly before it is in view", async () => {
    const scroller = await open();
    // Not `readyState`: Chromium loads a blob: address whatever this says.
    expect([video("oben").preload, video("unten").preload]).toEqual([
      "metadata",
      "none",
    ]);
    const below = () =>
      video("unten").getBoundingClientRect().top -
      scroller.getBoundingClientRect().bottom;
    scroller.scrollTop += below() - 200;
    expect(below()).toBeCloseTo(200, 0);
    await expect.poll(() => video("unten").preload).toBe("metadata");
  });
});

describe("a spoiler (GEL-112)", () => {
  const PICTURE =
    "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='300' height='200'/>";
  const opened = vi.fn();
  const shot = (id: string, spoiler = false): Attachment => ({
    id,
    filename: `${id}.png`,
    description: `Szene ${id}`,
    content_type: "image/png",
    size: 2048,
    width: 300,
    height: 200,
    spoiler,
  });
  const covers = () => page.getByRole("button", { name: "Spoiler anzeigen" });
  const link = (id: string) =>
    page.getByRole("link", { name: `Szene ${id} vergrößern` });
  const show = (attachments: Attachment[], moderates = false) =>
    render(
      <ModeratesHere.Provider value={moderates}>
        <OpenViewer.Provider value={opened}>
          <AttachmentList attachments={attachments} />
        </OpenViewer.Provider>
      </ModeratesHere.Provider>,
    );
  beforeEach(() => {
    media.video = PICTURE;
    opened.mockClear();
  });
  afterEach(() =>
    useInterfacePreferences.getState().patch({ spoilers: "click" }),
  );

  it("hides a picture until it is clicked, and only then opens it large", async () => {
    const { container } = await show([shot("a", true)]);
    await expect.element(covers()).toMatchTextContent("Spoiler");
    expect(container.innerHTML).not.toMatch(/Szene|a\.png/);
    const image = container.querySelector("img")!;
    expect(getComputedStyle(image).filter).toContain("blur");
    const before = container.querySelector("button")!.getBoundingClientRect();
    await covers().click();
    expect(opened).not.toHaveBeenCalled();
    await expect.element(covers()).not.toBeInTheDocument();
    // The picture keeps its box, and the keyboard its place.
    const after = link("a").element().getBoundingClientRect();
    expect([after.width, after.height]).toEqual([before.width, before.height]);
    expect(
      document.activeElement!.contains(link("a").element()) &&
        document.activeElement !== document.body,
    ).toBe(true);
    await link("a").click();
    expect(opened).toHaveBeenCalledOnce();
  });

  it("is stepped past in the viewer while it is covered", async () => {
    await show([shot("a"), shot("b", true), shot("c")]);
    const gallery = () =>
      (opened.mock.lastCall![0] as { gallery: { id: string }[] }).gallery.map(
        ({ id }) => id,
      );
    await link("a").click();
    expect(gallery()).toEqual(["a", "c"]);
    await covers().click();
    await link("a").click();
    expect(gallery()).toEqual(["a", "b", "c"]);
  });

  it("covers the last tile for a picture past it", async () => {
    const ids = ["a", "b", "c", "d", "e", "f", "g"];
    await show(ids.map((id) => shot(id, id === "g")));
    await covers().click();
    await page.getByRole("link", { name: /Szene f/ }).click();
    expect(
      (opened.mock.lastCall![0] as { gallery: unknown[] }).gallery,
    ).toHaveLength(7);
  });

  it("keeps the name of any other file behind the word", async () => {
    const { container } = await show([
      {
        id: "x",
        filename: "wer-stirbt.pdf",
        content_type: "application/pdf",
        size: 2048,
        spoiler: true,
      },
    ]);
    await expect.element(covers()).toMatchTextContent("Spoiler");
    expect(container.innerHTML).not.toContain("wer-stirbt");
    await covers().click();
    await expect.element(page.getByText("wer-stirbt.pdf")).toBeVisible();
  });

  it("covers the files of a search hit as well", async () => {
    const { container } = await render(
      <OpenViewer.Provider value={opened}>
        <SmallAttachments
          attachments={[
            shot("a", true),
            shot("b"),
            {
              id: "x",
              filename: "wer-stirbt.mp4",
              content_type: "video/mp4",
              size: 2048,
              spoiler: true,
            },
          ]}
        />
      </OpenViewer.Provider>,
    );
    await expect.element(link("b")).toBeVisible();
    expect(covers().elements()).toHaveLength(2);
    expect(container.innerHTML).not.toMatch(/Szene a|wer-stirbt/);
    expect(container.querySelector("video")).toBeNull();
    await covers().first().click();
    await expect.element(link("a")).toBeVisible();
    expect(opened).not.toHaveBeenCalled();
    await covers().click();
    await expect.element(page.getByText("wer-stirbt.mp4")).toBeVisible();
  });

  it("shows without a click where the setting says so", async () => {
    const { patch } = useInterfacePreferences.getState();
    patch({ spoilers: "moderated" });
    const theirs = await show([shot("a", true)]);
    await expect.element(covers()).toBeVisible();
    await theirs.unmount();
    const ours = await show([shot("a", true)], true);
    await expect.element(link("a")).toBeVisible();
    await ours.unmount();
    patch({ spoilers: "always" });
    await show([shot("a", true)]);
    await expect.element(link("a")).toBeVisible();
  });
});
