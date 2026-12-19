import { beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// The real check measures this machine's emoji font; every machine would
// hide other emoji.
const missing = vi.hoisted(() => ({ current: new Set<string>() }));
vi.mock("./emojiSupport.ts", () => ({
  useMissingEmoji: () => missing.current,
}));

import { emojiEntries } from "../messages/emojiData.ts";
import {
  bindEmojiToneAccount,
  chooseEmojiTone,
  resetEmojiToneForTests,
  useEmojiTone,
} from "../messages/emojiTone.ts";
import {
  bindEmojiUsageAccount,
  recordEmojiUse,
  resetEmojiUsageForTests,
} from "../messages/emojiUsage.ts";
import EmojiPicker from "./EmojiPicker.tsx";

beforeEach(() => {
  localStorage.clear();
  resetEmojiUsageForTests();
  bindEmojiUsageAccount("u1");
  resetEmojiToneForTests();
  bindEmojiToneAccount("u1");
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
  const group = (name: string) => screen.getByRole("group", { name });
  const category = (name: string) =>
    screen
      .getByRole("navigation", { name: "Kategorien" })
      .getByRole("button", { name, exact: true });
  return { screen, onSelect, search, cell, grid, group, category, frequent };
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
    const { frequent, group } = await renderPicker();
    await expect.element(frequent).toBeVisible();
    expect(emojiIn(frequent.element())).toEqual(["🎉", "👍"]);
    expect(
      frequent
        .element()
        .compareDocumentPosition(group("Gesichter und Gefühle").element()) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("shows at most 16", async () => {
    const T = Date.now();
    for (const entry of emojiEntries.slice(0, 20))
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

  it("hides the section while searching", async () => {
    recordEmojiUse("👍", "reaction", Date.now());
    const { search, frequent } = await renderPicker();
    await expect.element(frequent).toBeVisible();
    await userEvent.fill(search, "herz");
    await expect.element(frequent).not.toBeInTheDocument();
    await userEvent.clear(search);
    await expect.element(frequent).toBeVisible();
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
    const { frequent, group } = await renderPicker();
    const sectionCells = frequent.element().querySelectorAll("button");
    expect(sectionCells).toHaveLength(3);
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe(sectionCells[0]);
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(focused()).toBe(sectionCells[2]);
    await userEvent.keyboard("{ArrowDown}");
    const third = group("Gesichter und Gefühle")
      .element()
      .querySelectorAll("button")[2];
    expect(third.ariaLabel).toBe("grinsendes Gesicht mit lachenden Augen");
    expect(focused()).toBe(third);
    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe(sectionCells[2]);
  });

  it("keeps one cell in the tab order", async () => {
    const { grid } = await renderPicker();
    const tabbable = () => [
      ...grid.element().querySelectorAll('button[tabindex="0"]'),
    ];
    const cells = grid.element().querySelectorAll("button");
    expect(tabbable()).toEqual([cells[0]]);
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

describe("categories in one grid (GEL-347)", () => {
  const inView = () =>
    document.querySelector("nav [aria-current]")?.getAttribute("aria-label");

  /** The first heading in the visible part of the grid, and its distance
   * from the top edge. */
  function topHeading(grid: Element) {
    const { top, bottom } = grid.getBoundingClientRect();
    for (const heading of grid.querySelectorAll("h3")) {
      const box = heading.getBoundingClientRect();
      if (box.top >= top - 1 && box.bottom <= bottom)
        return [heading.textContent, Math.round(box.top - top)];
    }
    return null;
  }

  it("a click jumps to a category, and scrolling marks the one in view", async () => {
    const { grid, category } = await renderPicker();
    await expect.poll(inView).toBe("Gesichter und Gefühle");
    await userEvent.click(category("Essen und Trinken"));
    await expect.poll(inView).toBe("Essen und Trinken");
    expect(topHeading(grid.element())).toEqual(["Essen und Trinken", 0]);
    // Up out of it by one row: the category before.
    grid.element().scrollTop -= 48;
    await expect.poll(inView).toBe("Tiere und Natur");
    grid.element().scrollTop = grid.element().scrollHeight;
    await expect.poll(inView).toBe("Flaggen");
  });

  it("marks the last category though it is too short to reach the top", async () => {
    missing.current = new Set(
      emojiEntries
        .filter((entry) => entry.group === "Flaggen")
        .slice(3)
        .map((entry) => entry.emoji),
    );
    const { category } = await renderPicker();
    await userEvent.click(category("Flaggen"));
    await expect.poll(inView).toBe("Flaggen");
  });

  it("scrolls through every emoji, with only the rows near the view drawn", async () => {
    const { screen, grid } = await renderPicker();
    expect(screen.container.textContent).not.toContain("Weitere Emojis");
    const seen = new Set<string>();
    const element = grid.element();
    for (let top = 0; top < element.scrollHeight; top += 300) {
      element.scrollTop = top;
      await expect
        .poll(() => {
          // Something is drawn near the lower edge.
          const edge = element.getBoundingClientRect().bottom - 10;
          return [...element.querySelectorAll("button, h3")].some((drawn) => {
            const { top, bottom } = drawn.getBoundingClientRect();
            return top <= edge + 20 && bottom >= edge - 20;
          });
        })
        .toBe(true);
      const drawn = emojiIn(element);
      expect(drawn.length).toBeLessThan(200);
      for (const emoji of drawn) seen.add(emoji);
    }
    expect([...seen].sort()).toEqual(
      emojiEntries.map(({ emoji }) => emoji).sort(),
    );
  });

  it("a category ends a search and takes the arrow keys there", async () => {
    const { search, category, cell, grid } = await renderPicker();
    await userEvent.fill(search, "herz");
    await userEvent.click(category("Tiere und Natur"));
    await expect.element(search).toHaveValue("");
    await expect.poll(inView).toBe("Tiere und Natur");
    expect(topHeading(grid.element())).toEqual(["Tiere und Natur", 0]);
    await userEvent.tab();
    while (!focused()?.closest(".lr-emoji-grid")) await userEvent.tab();
    expect(focused()).toBe(cell("Affengesicht").element());
  });

  it("keeps the focused cell while it is scrolled out of view", async () => {
    const { grid, cell } = await renderPicker();
    await userEvent.keyboard("{ArrowDown}");
    grid.element().scrollTop = 5000;
    await expect.poll(inView).not.toBe("Gesichter und Gefühle");
    expect(focused()).toBe(cell("grinsendes Gesicht").element());
    await userEvent.keyboard("{ArrowRight}");
    expect(focused()).toBe(
      cell("grinsendes Gesicht mit großen Augen").element(),
    );
    await expect.poll(() => grid.element().scrollTop).toBe(0);
  });

  it("the arrow keys walk across categories and stay in view", async () => {
    const { grid, group } = await renderPicker();
    await userEvent.keyboard("{ArrowDown}");
    const smileys = emojiEntries.filter(
      (entry) => entry.group === "Gesichter und Gefühle",
    ).length;
    const rows = Math.ceil(smileys / 8);
    await userEvent.keyboard("{ArrowDown}".repeat(rows));
    const people = group("Menschen und Körper").element();
    expect(focused()).toBe(people.querySelector("button"));
    const visible = () => {
      const box = focused()!.getBoundingClientRect();
      const frame = grid.element().getBoundingClientRect();
      return box.top >= frame.top - 1 && box.bottom <= frame.bottom + 1;
    };
    await expect.poll(visible).toBe(true);
  });
});

describe("the skin tone (GEL-347)", () => {
  it("applies to the grid, the search and what is picked, and is remembered", async () => {
    const { screen, onSelect, search, cell } = await renderPicker();
    const button = screen.getByRole("button", { name: /^Hautfarbe/ });
    expect(button.element().ariaLabel).toBe("Hautfarbe: Standard");
    await userEvent.click(button);
    const tones = screen.getByRole("dialog", { name: "Hautfarbe" });
    expect(emojiIn(tones.element())).toEqual([
      "👋",
      "👋🏻",
      "👋🏼",
      "👋🏽",
      "👋🏾",
      "👋🏿",
    ]);
    await userEvent.click(
      tones.getByRole("button", { name: "Mittel", exact: true }),
    );
    await expect.element(button).toHaveAccessibleName("Hautfarbe: Mittel");
    await expect.element(tones).not.toBeInTheDocument();

    await userEvent.fill(search, "winkende");
    const hand = cell("winkende Hand: mittlere Hautfarbe");
    expect(hand.element().textContent).toBe("👋🏽");
    await userEvent.click(hand);
    await userEvent.fill(search, "konfettibombe");
    await userEvent.keyboard("{Enter}");
    expect(onSelect.mock.calls).toEqual([
      ["👋🏽", false],
      ["🎉", false],
    ]);

    resetEmojiToneForTests();
    bindEmojiToneAccount("u1");
    expect(useEmojiTone.getState().tone).toBe(3);
  });

  it("leaves the emoji used most as they were used", async () => {
    recordEmojiUse("👍🏿", "reaction", Date.now());
    chooseEmojiTone(1);
    const { frequent, onSelect } = await renderPicker();
    expect(emojiIn(frequent.element())).toEqual(["👍🏿"]);
    await userEvent.keyboard("{Enter}");
    expect(onSelect.mock.calls).toEqual([["👍🏿", false]]);
  });

  it("falls back to the emoji itself where this device lacks the tone", async () => {
    missing.current = new Set(["👋🏻"]);
    chooseEmojiTone(1);
    const { search, grid } = await renderPicker();
    await userEvent.fill(search, "winkende");
    expect(emojiIn(grid.element())).toEqual(["👋"]);
  });
});
