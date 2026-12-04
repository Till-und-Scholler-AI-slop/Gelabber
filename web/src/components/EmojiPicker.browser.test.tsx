import { beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// The real check measures this machine's emoji font; every machine would
// hide other emoji.
const missing = vi.hoisted(() => ({ current: new Set<string>() }));
vi.mock("./emojiSupport.ts", () => ({
  useMissingEmoji: () => missing.current,
}));

import data from "../messages/emoji-data.json";
import {
  bindEmojiUsageAccount,
  recordEmojiUse,
  resetEmojiUsageForTests,
} from "../messages/emojiUsage.ts";
import EmojiPicker from "./EmojiPicker.tsx";

// The tests run without the app's Tailwind build; these are the rules of
// the grid classes the picker uses at this 1280px wide viewport.
const layout = document.createElement("style");
layout.textContent = `
  .grid { display: grid; }
  .gap-1 { gap: 0.25rem; }
  .sm\\:grid-cols-8 { grid-template-columns: repeat(8, minmax(0, 1fr)); }
`;
document.head.append(layout);

beforeEach(() => {
  localStorage.clear();
  resetEmojiUsageForTests();
  bindEmojiUsageAccount("u1");
  missing.current = new Set();
});

async function renderPicker() {
  const onSelect = vi.fn();
  const screen = await render(<EmojiPicker onSelect={onSelect} />);
  const search = screen.getByRole("searchbox", { name: "Emoji suchen" });
  const cell = (name: string) =>
    screen.getByRole("button", { name, exact: true });
  const grid = screen.getByLabelText("Emoji-Auswahl", { exact: true });
  const frequent = screen.getByRole("group", { name: "Häufig verwendet" });
  return { screen, onSelect, search, cell, grid, frequent };
}

/** The emoji the section shows, in order. */
function emojiIn(element: Element): string[] {
  return [...element.querySelectorAll("button")].map(
    (button) => button.textContent ?? "",
  );
}

/** The button that has the keyboard. */
function focused(): Element | null {
  return document.activeElement;
}

describe("emoji picker (GEL-181)", () => {
  it("has no section for a new user", async () => {
    const { screen, grid } = await renderPicker();
    expect(screen.container.textContent).not.toContain("Häufig verwendet");
    expect(grid.element().querySelector("button")?.ariaLabel).toBe(
      "grinsendes Gesicht",
    );
  });

  it("opens with what was used most, ordered by use and recency", async () => {
    const T = Date.now();
    recordEmojiUse("🎉", "insert", T);
    recordEmojiUse("🎉", "insert", T);
    recordEmojiUse("👍", "reaction", T);
    const { frequent, grid } = await renderPicker();
    await expect.element(frequent).toBeVisible();
    expect(emojiIn(frequent.element())).toEqual(["🎉", "👍"]);
    expect(
      frequent.element().compareDocumentPosition(grid.element()) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("shows at most 16", async () => {
    const T = Date.now();
    for (const entry of data.emoji.slice(0, 20))
      recordEmojiUse(entry.emoji, "insert", T);
    const { frequent } = await renderPicker();
    expect(emojiIn(frequent.element())).toHaveLength(16);
  });

  it("leaves out what this device cannot draw", async () => {
    const T = Date.now();
    recordEmojiUse("👍", "reaction", T);
    recordEmojiUse("🎉", "reaction", T);
    recordEmojiUse("not-an-emoji", "insert", T);
    recordEmojiUse("not-an-emoji", "insert", T);
    missing.current = new Set(["👍"]);
    const first = await renderPicker();
    expect(emojiIn(first.frequent.element())).toEqual(["🎉"]);
    await first.screen.unmount();
    missing.current = new Set(["👍", "🎉"]);
    const second = await renderPicker();
    expect(second.screen.container.textContent).not.toContain(
      "Häufig verwendet",
    );
  });

  it("hides the section while searching or in a category", async () => {
    recordEmojiUse("👍", "reaction", Date.now());
    const { screen, search, frequent } = await renderPicker();
    await expect.element(frequent).toBeVisible();
    await userEvent.fill(search, "herz");
    await expect.element(frequent).not.toBeInTheDocument();
    await userEvent.clear(search);
    await expect.element(frequent).toBeVisible();
    await userEvent.selectOptions(
      screen.getByRole("combobox", { name: "Kategorie" }),
      "Flaggen",
    );
    await expect.element(frequent).not.toBeInTheDocument();
  });

  it("does not reorder while it is open", async () => {
    const T = Date.now();
    recordEmojiUse("🎉", "insert", T);
    recordEmojiUse("🎉", "insert", T);
    recordEmojiUse("👍", "reaction", T);
    const { frequent, search } = await renderPicker();
    for (let i = 0; i < 3; i++) recordEmojiUse("👍", "reaction");
    // Typing and clearing renders the picker again after the new uses.
    await userEvent.fill(search, "x");
    await expect.element(frequent).not.toBeInTheDocument();
    await userEvent.clear(search);
    await expect.element(frequent).toBeVisible();
    expect(emojiIn(frequent.element())).toEqual(["🎉", "👍"]);
  });

  it("moves with the arrow keys and returns to the search field", async () => {
    const { search, cell } = await renderPicker();
    expect(focused()).toBe(search.element());
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe(cell("grinsendes Gesicht").element());
    await userEvent.keyboard("{ArrowRight}");
    expect(focused()).toBe(
      cell("grinsendes Gesicht mit großen Augen").element(),
    );
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe(cell("umgekehrtes Gesicht").element());
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(focused()).toBe(search.element());
  });

  it("crosses from the section into the grid", async () => {
    const T = Date.now();
    recordEmojiUse("👍", "reaction", T);
    recordEmojiUse("🎉", "reaction", T);
    recordEmojiUse("❤️", "reaction", T);
    const { frequent, grid } = await renderPicker();
    const sectionCells = frequent.element().querySelectorAll("button");
    expect(sectionCells).toHaveLength(3);
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe(sectionCells[0]);
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(focused()).toBe(sectionCells[2]);
    await userEvent.keyboard("{ArrowDown}");
    const third = grid.element().querySelectorAll("button")[2];
    expect(third.ariaLabel).toBe("grinsendes Gesicht mit lachenden Augen");
    expect(focused()).toBe(third);
    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe(sectionCells[2]);
  });

  it("keeps one cell in the tab order", async () => {
    const { grid } = await renderPicker();
    const wrapper = grid.element().parentElement!;
    const tabbable = () => [
      ...wrapper.querySelectorAll('button[tabindex="0"]'),
    ];
    const cells = grid.element().querySelectorAll("button");
    expect(tabbable()).toEqual([cells[0]]);
    expect(wrapper.querySelectorAll('button[tabindex="-1"]').length).toBe(
      cells.length - 1,
    );
    await userEvent.keyboard("{ArrowDown}{ArrowRight}");
    expect(tabbable()).toEqual([cells[1]]);
  });

  it("Enter inserts the focused emoji, Shift+Enter keeps the picker open", async () => {
    const { onSelect, cell } = await renderPicker();
    await userEvent.keyboard("{ArrowDown}{ArrowRight}{Enter}");
    expect(onSelect.mock.calls).toEqual([["😃", false]]);
    await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
    expect(onSelect.mock.calls).toEqual([
      ["😃", false],
      ["😃", true],
    ]);
    expect(focused()).toBe(
      cell("grinsendes Gesicht mit großen Augen").element(),
    );
  });

  it("leaves Enter with Ctrl in the search field alone", async () => {
    const { onSelect, search } = await renderPicker();
    await expect.element(search).toHaveFocus();
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(onSelect).not.toHaveBeenCalled();
    // The same key without Ctrl picks: the field did get the key.
    await userEvent.keyboard("{Enter}");
    expect(onSelect).toHaveBeenCalledTimes(1);
  });

  it("Enter in the search field inserts the first match", async () => {
    const first = await renderPicker();
    await userEvent.fill(first.search, "daumen hoch");
    await userEvent.keyboard("{Enter}");
    expect(first.onSelect.mock.calls).toEqual([["👍", false]]);
    await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
    expect(first.onSelect.mock.calls).toEqual([
      ["👍", false],
      ["👍", true],
    ]);
    expect(focused()).toBe(first.search.element());
    await userEvent.fill(first.search, "zzzzqq");
    await userEvent.keyboard("{Enter}");
    expect(first.onSelect).toHaveBeenCalledTimes(2);
    await first.screen.unmount();

    recordEmojiUse("🎉", "insert", Date.now());
    const second = await renderPicker();
    await userEvent.keyboard("{Enter}");
    expect(second.onSelect.mock.calls).toEqual([["🎉", false]]);
  });

  it("a click inserts, Shift+click keeps the picker open", async () => {
    const { onSelect, cell } = await renderPicker();
    await userEvent.click(cell("grinsendes Gesicht"));
    expect(onSelect.mock.calls).toEqual([["😀", false]]);
    await userEvent.click(cell("grinsendes Gesicht"), {
      modifiers: ["Shift"],
    });
    expect(onSelect.mock.calls).toEqual([
      ["😀", false],
      ["😀", true],
    ]);
  });
});
