// A server's own emoji (GEL-349) in the message row, the picker and the
// suggestions.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
vi.mock("./emojiSupport.ts", () => ({ useMissingEmoji: () => new Set() }));

import { useSession } from "../auth/store.ts";
import type { Message, Reaction } from "../messages/types.ts";
import type { ServerEmoji } from "../servers/types.ts";
import EmojiPicker from "./EmojiPicker.tsx";
import { resetEditDrafts } from "./editDrafts.ts";
import { MessageRow } from "./MessageRow.tsx";
import { ServerEmojiContext } from "./serverEmojiContext.ts";
import "./chat.css";

const ID = "0b9cbb7a-5f10-4a6e-8b1c-1f6f3f0a9d01";
const GONE = "0b9cbb7a-5f10-4a6e-8b1c-1f6f3f0a9d02";
const PICTURE =
  "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='64' height='64'/%3E";
const party: ServerEmoji = {
  id: ID,
  name: "party",
  url: PICTURE,
  uploader_id: "u1",
  created_at: "2026-12-19T10:00:00Z",
};

beforeEach(() => {
  resetEditDrafts();
  sent.api.mockReset();
  sent.api.mockReturnValue(new Promise(() => {}));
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

function row(
  content: string,
  reactions: Reaction[] = [],
  emoji: ServerEmoji[] = [party],
  onEdit: (content: string) => void = () => {},
) {
  const message: Message = {
    id: "m1",
    channel_id: "c1",
    author: { id: "u1", name: "Ada", avatar_url: null },
    content,
    created_at: "2026-12-19T10:00:00Z",
    edited_at: null,
    attachments: [],
    reactions,
    mentions: [],
    mention_everyone: false,
  };
  return (
    <QueryClientProvider client={new QueryClient()}>
      <ServerEmojiContext.Provider value={emoji}>
        <MessageRow
          message={message}
          continued={false}
          mine
          canSend
          canReact
          canDelete
          canModerate={false}
          onEdit={onEdit}
          onDelete={() => {}}
        />
      </ServerEmojiContext.Provider>
    </QueryClientProvider>
  );
}

const picture = (name: string) => page.getByRole("img", { name });

describe("in a message", () => {
  it("is a picture at text size under its name of today, and larger alone", async () => {
    const screen = await render(row(`Los <:feier:${ID}> geht es`));
    await expect.element(picture(":party:")).toBeVisible();
    const small = picture(":party:").element().getBoundingClientRect();
    expect(small.height).toBeLessThan(26);
    expect(small.width).toBeCloseTo(small.height, 0);
    await screen.rerender(row(`<:feier:${ID}>`));
    const large = picture(":party:").element().getBoundingClientRect();
    expect(large.height).toBeGreaterThan(small.height * 1.5);
  });

  it("is `:name:` where the server does not have it", async () => {
    const screen = await render(row(`Los <:wow:${GONE}>`));
    await expect.element(page.getByText("Los :wow:")).toBeVisible();
    // Deleted while the message shows.
    await screen.rerender(row(`Los <:party:${ID}>`, [], []));
    await expect.element(page.getByText("Los :party:")).toBeVisible();
    await expect.element(picture(":party:")).not.toBeInTheDocument();
  });

  it("stays hidden in a spoiler until that is revealed", async () => {
    const screen = await render(row(`||<:party:${ID}>||`));
    const image = () => screen.container.querySelector("img.lr-server-emoji")!;
    expect(getComputedStyle(image()).visibility).toBe("hidden");
    expect(image().getAttribute("title")).toBeNull();
    await userEvent.click(page.getByRole("button", { name: /Spoiler/ }));
    await expect.element(picture(":party:")).toBeVisible();
  });

  it("is edited as `:name:` and saved as the same emoji", async () => {
    const onEdit = vi.fn();
    await render(row(`Los <:party:${ID}>`, [], [party], onEdit));
    await userEvent.hover(page.getByRole("article"));
    await userEvent.click(
      page.getByRole("button", { name: "Weitere Aktionen" }),
    );
    await userEvent.click(page.getByRole("menuitem", { name: "Bearbeiten" }));
    const editor = page.getByRole("combobox");
    await expect.element(editor).toHaveValue("Los :party:");
    await editor.fill("Auf :party:");
    await userEvent.keyboard("{Enter}");
    await vi.waitFor(() => expect(onEdit).toHaveBeenCalledOnce());
    expect(onEdit.mock.calls[0]![0]).toBe(`Auf <:party:${ID}>`);
  });
});

describe("as a reaction", () => {
  const given = (id: string, name: string, ...user_ids: string[]) => ({
    emoji: `<:${name}:${id}>`,
    user_ids,
  });

  it("shows its picture and name, and goes with its emoji", async () => {
    const reactions = [given(ID, "feier", "u2"), given(GONE, "wow", "u2")];
    const screen = await render(row("Hallo", reactions));
    const chips = () =>
      [...screen.container.querySelectorAll(".lr-reaction")].map(
        (chip) => chip.ariaLabel,
      );
    expect(chips()).toHaveLength(1);
    expect(chips()[0]).toContain(":party:");
    const chip = screen.container.querySelector(".lr-reaction img")!;
    expect(chip.getAttribute("src")).toBe(PICTURE);
    await screen.rerender(row("Hallo", reactions, []));
    expect(chips()).toEqual([]);
  });

  it("picked after a rename, joins the reaction that is there", async () => {
    await render(row("Hallo", [given(ID, "feier", "u2")]));
    await userEvent.hover(page.getByRole("article"));
    await userEvent.click(
      page.getByRole("button", { name: "Reaktion hinzufügen" }),
    );
    await userEvent.click(
      page.getByRole("button", { name: ":party:", exact: true }),
    );
    expect(sent.api).toHaveBeenCalledWith(
      `/messages/m1/reactions/${encodeURIComponent(`<:feier:${ID}>`)}`,
      { method: "PUT" },
    );
  });
});

describe("in the picker", () => {
  it("comes first in a section of its own, and first in a search", async () => {
    const onSelect = vi.fn();
    const screen = await render(
      <ServerEmojiContext.Provider value={[party]}>
        <EmojiPicker onSelect={onSelect} />
      </ServerEmojiContext.Provider>,
    );
    const group = screen.getByRole("group", { name: "Emojis dieses Servers" });
    await expect.element(group).toBeVisible();
    const first = () =>
      screen.container.querySelector<HTMLElement>("[data-cell='0']")!;
    expect(first().ariaLabel).toBe(":party:");
    await screen.getByRole("searchbox", { name: "Emoji suchen" }).fill("part");
    expect(first().ariaLabel).toBe(":party:");
    await userEvent.keyboard("{Enter}");
    expect(onSelect).toHaveBeenCalledWith(`<:party:${ID}>`, false);
  });

  it("has no such section where there are none", async () => {
    const screen = await render(<EmojiPicker onSelect={() => {}} />);
    await expect
      .element(screen.getByRole("group", { name: "Emojis dieses Servers" }))
      .not.toBeInTheDocument();
  });
});
