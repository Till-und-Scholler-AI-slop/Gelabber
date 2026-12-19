import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { createRef } from "react";
import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import type { SendAttempt } from "../messages/pending.ts";
import type { Gif, Message } from "../messages/types.ts";
import { Composer } from "./Composer.tsx";
import { MessageRow } from "./MessageRow.tsx";
import type { ComposerHandle } from "./messagePaneContext.ts";
import "./chat.css";

/** Klipy's GIF `name`, as a message and the favourites keep it, or with
 *  Klipy's `token` as a search answers it. Its picture loads nowhere. */
const gif = (name: string, token = ""): Gif => ({
  provider: "klipy",
  slug: `${name}${token}`,
  title: name,
  width: 200,
  height: 150,
  url: `https://static.klipy.com/${name}.webp`,
  still: null,
});

let favourites: Gif[];
let max: number;
let status: { enabled: boolean; provider: string; favourites?: boolean };
let refusal: ApiError | null;
let requests: string[];
let channel = 0;

beforeEach(() => {
  favourites = [];
  max = 100;
  status = { enabled: true, provider: "klipy", favourites: true };
  refusal = null;
  requests = [];
  channel += 1;
  sent.mutate.mockReset();
  server.api.mockReset();
  server.api.mockImplementation(
    async (path: string, init?: { method?: string }) => {
      requests.push(`${init?.method ?? "GET"} ${path}`);
      if (path === "/gifs") return status;
      if (path.startsWith("/gifs/trending"))
        return {
          gifs: [gif("Hund", "--a1"), gif("Katze", "--b2")],
          next_page: null,
        };
      if (path.startsWith("/gifs/search"))
        return { gifs: [gif("Applaus", "--c3")], next_page: null };
      if (path === "/gifs/favourites") return { gifs: [...favourites], max };
      const slug = path.split("/gifs/favourites/")[1];
      if (!slug) throw new ApiError("not_found", 404, path);
      if (refusal) throw refusal;
      if (init?.method === "DELETE") {
        favourites = favourites.filter((kept) => kept.slug !== slug);
        return undefined;
      }
      const kept = gif(slug.split("--")[0]!);
      favourites = [kept, ...favourites];
      return kept;
    },
  );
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
});

const handle = createRef<ComposerHandle>();

async function openComposer() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <Composer
        handle={handle}
        channelId={`gifs-${channel}`}
        channelName="allgemein"
        canSend
        canSendFiles
        mention="#"
        author={{ id: "u1", name: "Ada", avatar_url: null }}
        attempts={[]}
        onSent={() => {}}
        onShowAttempt={() => {}}
      />
    </QueryClientProvider>,
  );
  await expect.element(gifButton()).toBeVisible();
}

const field = () =>
  page.getByRole("combobox", { name: "Nachricht an #allgemein" });
const gifButton = () => page.getByRole("button", { name: "GIF senden" });
const tile = (name: string) =>
  page.getByRole("button", { name: `GIF: ${name}`, exact: true });
const star = (name: string) =>
  page.getByRole("button", { name: `GIF: ${name}, Favorit` });
const removeChip = (name: string) =>
  page.getByRole("button", { name: `GIF: ${name} entfernen` });
const headings = () =>
  page
    .getByRole("heading", { level: 3 })
    .elements()
    .map((heading) => heading.textContent);

async function pick(name: string) {
  await gifButton().click();
  await tile(name).click();
}

const attach = (...files: File[]) =>
  userEvent.upload(document.querySelector("input[type=file]")!, files);

describe("a GIF with text", () => {
  // Formatting (GEL-333) puts one more button into the row on a touch screen.
  it("can be picked beside a written text on a phone", async () => {
    await page.viewport(360, 740);
    const real = window.matchMedia.bind(window);
    const touch = vi.spyOn(window, "matchMedia").mockImplementation((query) =>
      query === "(pointer: coarse)"
        ? ({
            matches: true,
            addEventListener: () => {},
            removeEventListener: () => {},
          } as unknown as MediaQueryList)
        : real(query),
    );
    onTestFinished(async () => {
      touch.mockRestore();
      await page.viewport(1280, 800);
    });
    await openComposer();
    await userEvent.fill(field(), "Schau mal");
    await expect
      .element(page.getByRole("button", { name: "Text formatieren" }))
      .toBeVisible();
    await pick("Hund");
    await expect.element(removeChip("Hund")).toBeVisible();
    expect(sent.mutate).not.toHaveBeenCalled();
    // The text keeps its room: no button stands beside it.
    const text = field().element().getBoundingClientRect();
    for (const name of ["GIF senden", "Text formatieren", "Senden"])
      expect(
        page
          .getByRole("button", { name, exact: true })
          .element()
          .getBoundingClientRect().top,
      ).toBeGreaterThanOrEqual(text.bottom);
  });

  it("waits as a chip for the text and goes out with it", async () => {
    await openComposer();
    await field().fill("Schau mal");
    await pick("Hund");
    await expect.element(removeChip("Hund")).toBeVisible();
    expect(sent.mutate).not.toHaveBeenCalled();
    // Another pick replaces it: one GIF per message.
    await pick("Katze");
    await expect.element(removeChip("Katze")).toBeVisible();
    await expect.element(removeChip("Hund")).not.toBeInTheDocument();
    await field().click();
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        content: "Schau mal",
        gif: expect.objectContaining({ slug: "Katze--b2", query: "" }),
      }),
    );
    await expect.element(removeChip("Katze")).not.toBeInTheDocument();
    await expect.element(field()).toHaveValue("");
  });

  // Enter may come before the names are loaded (GEL-344): the GIF waits too.
  it("goes out with a text whose :name: became its emoji", async () => {
    await openComposer();
    await field().fill("Schau :smile:");
    await pick("Hund");
    await field().click();
    await userEvent.keyboard("{Enter}");
    await vi.waitFor(() => expect(sent.mutate).toHaveBeenCalledOnce());
    expect(sent.mutate).toHaveBeenCalledWith(
      expect.objectContaining({
        content: "Schau 😄",
        gif: expect.objectContaining({ slug: "Hund--a1" }),
      }),
    );
    await expect.element(removeChip("Hund")).not.toBeInTheDocument();
    await expect.element(field()).toHaveValue("");
  });

  it("goes without its text, and the text without it", async () => {
    await openComposer();
    await field().fill("Schau mal");
    await pick("Hund");
    await field().fill("");
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).toHaveBeenLastCalledWith(
      expect.objectContaining({
        content: "",
        gif: expect.objectContaining({ slug: "Hund--a1" }),
      }),
    );
    await field().fill("Nur Text");
    await pick("Hund");
    await removeChip("Hund").click();
    await expect.element(field()).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).toHaveBeenLastCalledWith(
      expect.objectContaining({ content: "Nur Text", gif: undefined }),
    );
  });

  it("is sent at once from an empty composer", async () => {
    await openComposer();
    await pick("Hund");
    expect(sent.mutate).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        content: "",
        gif: expect.objectContaining({ slug: "Hund--a1" }),
      }),
    );
  });

  it("does not go together with files, and each side says so", async () => {
    await openComposer();
    await field().fill("Schau mal");
    await pick("Hund");
    await attach(new File(["Liste"], "liste.txt", { type: "text/plain" }));
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Dateien gehen nicht zusammen mit einem GIF. Entferne zuerst das GIF.",
      );
    await expect.element(page.getByText("liste.txt")).not.toBeInTheDocument();
    await removeChip("Hund").click();
    await attach(new File(["Liste"], "liste.txt", { type: "text/plain" }));
    await expect.element(page.getByText("liste.txt")).toBeVisible();
    await expect.element(gifButton()).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(gifButton())
      .toHaveAccessibleDescription("Ein GIF geht nicht zusammen mit Dateien.");
  });

  it("comes back with its text from an unsent message, if it has room", async () => {
    const attempt = {
      id: "a1",
      channelId: `gifs-${channel}`,
      content: "Schau mal",
      files: [],
      gif: { slug: "Hund--a1", query: "", gif: gif("Hund", "--a1") },
    } as unknown as SendAttempt;
    await openComposer();
    handle.current!.takeBack(attempt);
    await expect.element(removeChip("Hund")).toBeVisible();
    await expect.element(field()).toHaveValue("Schau mal");
    handle.current!.takeBack({ ...attempt, content: "Noch eins" });
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Sende oder entferne zuerst, was hier angehängt ist.");
    await expect.element(field()).toHaveValue("Schau mal");
  });

  // Remove in v0.24, with `GifStatus.favourites`.
  it("goes alone to a server before v0.23, which gets no stars", async () => {
    delete status.favourites;
    await openComposer();
    await field().fill("Schau mal");
    await gifButton().click();
    await expect.element(tile("Hund")).toBeVisible();
    await expect.element(star("Hund")).not.toBeInTheDocument();
    await tile("Hund").click();
    expect(sent.mutate).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ content: "" }),
    );
    await expect.element(field()).toHaveValue("Schau mal");
    expect(requests).not.toContain("GET /gifs/favourites");
  });
});

describe("favourite GIFs", () => {
  it("lead the picker, before the topics and the trending GIFs", async () => {
    await openComposer();
    await gifButton().click();
    await expect.element(star("Hund")).toBeInTheDocument();
    expect(headings()).toEqual(["Themen", "Angesagt"]);
    await star("Hund").click();
    await expect.poll(headings).toEqual(["Favoriten", "Themen", "Angesagt"]);
    await expect
      .element(star("Hund").first())
      .toHaveAttribute("aria-pressed", "true");
    await expect
      .element(star("Hund").last())
      .toHaveAttribute("aria-pressed", "true");
    expect(requests).toContain("PUT /gifs/favourites/Hund--a1");
    await star("Hund").first().click();
    await expect.poll(headings).toEqual(["Themen", "Angesagt"]);
    await expect.poll(() => favourites).toEqual([]);
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("show two rows until all are asked for, and go while searching", async () => {
    favourites = Array.from({ length: 8 }, (_, n) => gif(`Alt${n}`));
    await openComposer();
    await gifButton().click();
    await expect.element(tile("Alt5")).toBeInTheDocument();
    await expect.element(tile("Alt6")).not.toBeInTheDocument();
    await page
      .getByRole("button", { name: "Alle 8 Favoriten anzeigen" })
      .click();
    await expect.element(tile("Alt7")).toBeInTheDocument();
    await page.getByRole("button", { name: "Danke" }).click();
    await expect.element(tile("Applaus")).toBeVisible();
    expect(requests).toContain("GET /gifs/search?q=Danke");
    expect(headings()).toEqual([]);
    const search = page.getByRole("searchbox", { name: "GIF suchen" });
    await expect.element(search).toHaveFocus();
    await expect.element(search).toHaveValue("Danke");
  });

  it("say when the list is full instead of dropping the oldest", async () => {
    favourites = [gif("Alt")];
    max = 1;
    const full = "Du hast schon 100 GIF-Favoriten. Entferne zuerst einen.";
    await openComposer();
    await gifButton().click();
    await expect.element(star("Hund")).toHaveAttribute("aria-disabled", "true");
    await expect.element(star("Hund")).toHaveAccessibleDescription(full);
    await userEvent.click(star("Hund"), { force: true });
    await expect
      .element(page.getByRole("alert").filter({ hasText: full }))
      .toBeVisible();
    expect(requests.some((request) => request.startsWith("PUT"))).toBe(false);
    await expect.element(star("Alt")).toHaveAttribute("aria-pressed", "true");
  });

  it("take a star back that the server turned down, and say why", async () => {
    refusal = new ApiError("not_found", 404, "x");
    await openComposer();
    await gifButton().click();
    await star("Hund").click();
    await expect
      .element(
        page
          .getByRole("alert")
          .filter({ hasText: "Dieses GIF ist nicht mehr verfügbar." }),
      )
      .toBeVisible();
    await expect.poll(headings).toEqual(["Themen", "Angesagt"]);
    await expect.element(star("Hund")).toHaveAttribute("aria-pressed", "false");
  });

  it("stand for a picture that no longer loads, and can be removed", async () => {
    favourites = [gif("Weg")];
    await openComposer();
    await gifButton().click();
    await expect.element(tile("Weg")).toHaveTextContent("GIF");
    await star("Weg").click();
    await expect.element(tile("Weg")).not.toBeInTheDocument();
  });
});

describe("a GIF in a message", () => {
  const message = (more: Partial<Message>): Message => ({
    id: "m1",
    channel_id: "c1",
    author: { id: "u1", name: "Ada", avatar_url: null },
    content: "Schau mal",
    created_at: "2026-11-27T18:00:00Z",
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    gif: gif("Hund"),
    ...more,
  });
  const onEdit = vi.fn();
  const open = (shown: Message) =>
    render(
      <QueryClientProvider client={new QueryClient()}>
        <MessageRow
          message={shown}
          continued={false}
          mine

          canSend
          canReact
          canDelete
          canModerate={false}
          onEdit={onEdit}
          onDelete={() => {}}
        />
      </QueryClientProvider>,
    );
  const edit = () => page.getByRole("button", { name: "Nachricht bearbeiten" });

  it("stands under its text and can be starred", async () => {
    await open(message({}));
    const text = page.getByText("Schau mal").element().getBoundingClientRect();
    const picture = page
      .getByRole("button", { name: "GIF: Hund, Animation" })
      .element()
      .getBoundingClientRect();
    expect(text.bottom).toBeLessThanOrEqual(picture.top);
    await star("Hund").click();
    await expect.element(star("Hund")).toHaveAttribute("aria-pressed", "true");
    await expect.poll(() => favourites).toEqual([gif("Hund")]);
  });

  it("lets its text be edited, also to nothing; alone it has none", async () => {
    onEdit.mockReset();
    const screen = await open(message({}));
    await edit().click();
    await page.getByRole("combobox").fill("");
    await userEvent.keyboard("{Enter}");
    expect(onEdit).toHaveBeenCalledExactlyOnceWith("", expect.any(Function), {
      removed: [],
      spoilers: {},
    });
    await screen.unmount();
    await open(message({ id: "m2", content: "" }));
    await expect.element(star("Hund")).toBeInTheDocument();
    await expect.element(edit()).not.toBeInTheDocument();
  });
});
