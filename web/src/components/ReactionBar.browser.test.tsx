// Who reacted, several reactions in a row and the double tap (GEL-100), on
// the message's row.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
// Every emoji counts as drawable: the real check depends on the machine's fonts.
vi.mock("./emojiSupport.ts", () => ({ useMissingEmoji: () => new Set() }));

import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import type { Message, Reaction } from "../messages/types.ts";
import { MentionContext } from "./mentionContext.ts";
import { OpenProfile } from "./messagePaneContext.ts";
import { MessageRow } from "./MessageRow.tsx";

const openProfile = vi.fn();

beforeEach(() => {
  sent.api.mockReset();
  // A request that stays open.
  sent.api.mockReturnValue(new Promise(() => {}));
  openProfile.mockReset();
  useInterfacePreferences.getState().patch({ defaultReaction: "👍" });
  useSession.setState({
    status: "authenticated",
    user: {
      id: "me",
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

async function renderRow(
  reactions: Reaction[],
  {
    content = "Treffen wir uns um acht?",
    canReact = true,
    canModerate = false,
    readOnly = false,
  } = {},
) {
  const message: Message = {
    id: "m1",
    channel_id: "c1",
    author: { id: "bob", name: "Bob", avatar_url: null },
    content,
    created_at: "2026-12-19T10:00:00Z",
    edited_at: null,
    attachments: [],
    reactions,
    mentions: [],
    mention_everyone: false,
  };
  const members = [
    { id: "me", name: "Ada" },
    { id: "bob", name: "Bob" },
    { id: "cleo", name: "Cleo" },
    { id: "relay", name: "Relay", bot: true },
  ];
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <MentionContext.Provider
        value={{
          members,
          mentionable: members,
          roles: [],
          channels: [],
          me: "me",
          keywords: false,
        }}
      >
        <OpenProfile.Provider value={openProfile}>
          <MessageRow
            message={message}
            continued={false}
            mine={false}
            canSend
            canReact={canReact}
            canDelete={false}
            canModerate={canModerate}
            readOnly={readOnly}
            onEdit={() => {}}
            onDelete={() => {}}
          />
        </OpenProfile.Provider>
      </MentionContext.Provider>
    </QueryClientProvider>,
  );
}

const votes = () =>
  sent.api.mock.calls.map(([path, { method }]) => [
    method,
    decodeURIComponent((path as string).split("/reactions/")[1]!),
  ]);
const row = () => page.getByRole("article");
const chip = (emoji: string) =>
  row().getByRole("button", { name: new RegExp(`^${emoji}: `) });
const dialog = page.getByRole("dialog", { name: "Reaktionen", exact: true });
const people = () =>
  [...dialog.element().querySelectorAll("li")].map((li) => li.textContent);

/** Pointer events of one finger on `target`, as a browser sends them. */
function finger(target: Element) {
  const box = target.getBoundingClientRect();
  return (type: string) =>
    target.dispatchEvent(
      new PointerEvent(type, {
        pointerType: "touch",
        isPrimary: true,
        bubbles: true,
        cancelable: true,
        clientX: box.left + 5,
        clientY: box.top + 5,
      }),
    );
}
function doubleTap(target: Element) {
  const touch = finger(target);
  for (const type of ["down", "up", "down", "up"]) touch(`pointer${type}`);
}

describe("„Reaktionen ansehen“", () => {
  const given = [
    { emoji: "👍", user_ids: ["bob", "gone", "me"] },
    { emoji: "🎉", user_ids: ["cleo"] },
  ];
  async function openFromMenu() {
    await userEvent.click(
      row().getByRole("button", { name: "Weitere Aktionen" }),
    );
    await userEvent.click(
      page.getByRole("menuitem", { name: "Reaktionen ansehen" }),
    );
    await expect.element(dialog).toBeVisible();
  }

  it("lists the people of each emoji, also who left, and opens a profile", async () => {
    await renderRow(given);
    await openFromMenu();
    const tab = (name: string) => dialog.getByRole("tab", { name });
    await expect
      .element(tab("👍: 3 Reaktionen"))
      .toHaveAttribute("aria-selected", "true");
    await expect.element(tab("👍: 3 Reaktionen")).toHaveFocus();
    expect(people()).toEqual(["BBob", "Ehemaliges Mitglied", "AAdaEntfernen"]);
    // Someone who left has no card.
    await expect
      .element(dialog.getByRole("button", { name: "Ehemaliges Mitglied" }))
      .not.toBeInTheDocument();
    await userEvent.keyboard("{ArrowDown}");
    await expect.element(tab("🎉: 1 Reaktion")).toHaveFocus();
    expect(people()).toEqual(["CCleo"]);
    await userEvent.click(dialog.getByRole("button", { name: "Cleo" }));
    expect(openProfile).toHaveBeenCalledExactlyOnceWith("cleo");
    expect(sent.api).not.toHaveBeenCalled();
  });

  // GEL-292
  it("labels a bot among them", async () => {
    await renderRow([{ emoji: "👍", user_ids: ["bob", "relay"] }]);
    await openFromMenu();
    expect(people()).toEqual(["BBob", "RRelayBot"]);
  });

  it("takes my own reaction back, and closes with the last one", async () => {
    await renderRow([{ emoji: "👍", user_ids: ["me"] }], { canReact: false });
    await openFromMenu();
    await userEvent.click(
      dialog.getByRole("button", { name: "Reaktion 👍 entfernen" }),
    );
    await expect.poll(votes).toEqual([["DELETE", "👍"]]);
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(chip("👍")).not.toBeInTheDocument();
  });

  it("only shows in a role preview", async () => {
    await renderRow(given, { readOnly: true });
    await userEvent.click(
      row().getByRole("button", { name: "Weitere Aktionen" }),
    );
    await userEvent.click(
      page.getByRole("menuitem", { name: "Reaktionen ansehen" }),
    );
    await expect.element(dialog).toBeVisible();
    expect(people()).toEqual(["BBob", "Ehemaliges Mitglied", "AAda"]);
  });

  it("opens at its emoji from a held chip, also where I may not react", async () => {
    await renderRow(given, { canReact: false });
    finger(chip("🎉").element())("pointerdown");
    await expect.element(dialog).toBeVisible();
    expect(people()).toEqual(["CCleo"]);
    expect(sent.api).not.toHaveBeenCalled();
  });

  it("opens from a moderator's menu of a chip", async () => {
    await renderRow(given, { canModerate: true });
    finger(chip("🎉").element())("pointerdown");
    await userEvent.click(
      page
        .getByRole("menu", { name: "Reaktionen 🎉" })
        .getByRole("menuitem", { name: "Reaktionen ansehen" }),
    );
    await expect.element(dialog).toBeVisible();
    expect(people()).toEqual(["CCleo"]);
  });
});

it("Shift+Enter gives several reactions at once from „+“, marked in the grid", async () => {
  await renderRow([{ emoji: "😀", user_ids: ["me", "bob"] }]);
  // The ring, as after the arrow keys.
  await userEvent.keyboard("{Tab}");
  (row().element() as HTMLElement).focus();
  await userEvent.keyboard("+");
  const picker = page.getByRole("dialog", { name: "Reaktion auswählen" });
  const cell = (name: string) =>
    picker.getByRole("button", { name, exact: true });
  await expect
    .element(cell("grinsendes Gesicht"))
    .toHaveAttribute("aria-pressed", "true");
  await expect
    .element(picker.getByRole("searchbox", { name: "Emoji suchen" }))
    .toHaveFocus();
  await userEvent.keyboard("{ArrowDown}{ArrowRight}");
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
  await userEvent.keyboard("{ArrowRight}");
  // Not after an answer: both requests are still open.
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
  await expect.poll(votes).toEqual([
    ["PUT", "😃"],
    ["PUT", "😄"],
  ]);
  for (const emoji of ["😀", "😃", "😄"])
    await expect
      .element(
        picker
          .getByRole("button", { pressed: true })
          .filter({ hasText: emoji }),
      )
      .toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(picker).not.toBeInTheDocument();
  await expect.element(row()).toHaveFocus();
  await expect.element(chip("😄")).toHaveAttribute("aria-pressed", "true");
});

describe("a double tap", () => {
  it("gives the default reaction, and takes it back", async () => {
    const answer = (user_ids: string[]) =>
      sent.api.mockResolvedValueOnce({ reactions: [{ user_ids }] });
    answer(["me"]);
    const first = await renderRow([]);
    doubleTap(first.getByText("Treffen wir uns um acht?").element());
    await expect.poll(votes).toEqual([["PUT", "👍"]]);
    await first.unmount();
    sent.api.mockClear();
    const second = await renderRow([{ emoji: "👍", user_ids: ["me"] }]);
    doubleTap(second.getByText("Treffen wir uns um acht?").element());
    await expect.poll(votes).toEqual([["DELETE", "👍"]]);
  });

  it("uses the emoji chosen in the settings", async () => {
    useInterfacePreferences.getState().patch({ defaultReaction: "🎉" });
    const screen = await renderRow([]);
    doubleTap(screen.getByText("Treffen wir uns um acht?").element());
    await expect.poll(votes).toEqual([["PUT", "🎉"]]);
  });

  it("leaves links and chips their own meaning, and needs the right to react", async () => {
    const quiet = await renderRow([], { canReact: false });
    doubleTap(quiet.getByText("Treffen wir uns um acht?").element());
    await quiet.unmount();
    const screen = await renderRow([{ emoji: "😀", user_ids: ["bob"] }], {
      content: "Der Plan: https://a.example/plan",
    });
    doubleTap(screen.getByRole("link").element());
    doubleTap(chip("😀").element());
    doubleTap(row().element().querySelector(".lr-message-text")!);
    // The last one alone counts.
    await expect.poll(votes).toEqual([["PUT", "👍"]]);
  });
});
