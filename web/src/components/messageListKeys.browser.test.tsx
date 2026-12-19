import { useRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useMessageListKeys } from "./messageListKeys.ts";

const ids = Array.from({ length: 10 }, (_, i) => `m${i}`);

type Props = {
  /** The rows drawn, by index: the others are out of the drawn range. */
  drawn: number[];
  scrollToIndex: (index: number) => void;
  /** The row whose button its component takes out of the Tab order. */
  untabbable?: number;
  /** The row whose button its component hides. */
  hidden?: number;
};

// The list's keys on plain rows, each a message with one button, whose
// drawn range the test sets: a row asked for is drawn when the test says.
function Rows({ drawn, scrollToIndex, untabbable, hidden }: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const keys = useMessageListKeys({
    scrollRef,
    contentRef,
    ids: () => ids,
    scrollToIndex,
  });
  return (
    <>
      <button type="button">Davor</button>
      <div
        ref={scrollRef}
        role="log"
        {...keys}
        style={{ height: 300, overflowY: "auto" }}
      >
        <div ref={contentRef}>
          {drawn.map((i) => (
            <div key={ids[i]} data-index={i}>
              <div className="lr-message-row" tabIndex={-1} role="article">
                Zeile {i}{" "}
                <button
                  type="button"
                  tabIndex={untabbable === i ? -1 : undefined}
                  hidden={hidden === i}
                >
                  Knopf {i}
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
      <button type="button">Danach</button>
    </>
  );
}

async function mount(props: Props) {
  const screen = await render(<Rows {...props} />);
  const row = (i: number) =>
    screen.getByRole("article").filter({ hasText: `Zeile ${i}` });
  const button = (i: number) =>
    screen.getByRole("button", { name: `Knopf ${i}`, includeHidden: true });
  return {
    row,
    button,
    before: screen.getByRole("button", { name: "Davor" }),
    after: screen.getByRole("button", { name: "Danach" }),
    rerender: (next: Partial<Props>) =>
      screen.rerender(<Rows {...props} {...next} />),
  };
}

const active = () => document.activeElement;

describe("message list keys: rows drawn later (GEL-438)", () => {
  it("focuses a row asked for by ↑ once it is drawn", async () => {
    const scrollToIndex = vi.fn();
    const { row, button, rerender } = await mount({
      drawn: [5, 6, 7, 8, 9],
      scrollToIndex,
    });
    row(5).element().focus();
    await userEvent.keyboard("{ArrowUp}");
    expect(scrollToIndex).toHaveBeenCalledWith(4);
    expect(active()).toBe(row(5).element());
    await rerender({ drawn: [4, 5, 6, 7, 8, 9] });
    await expect.element(row(4)).toHaveFocus();
    // The Tab order went along, from the row before to this one.
    await expect.element(button(4)).toHaveAttribute("tabindex", "0");
    await expect.element(button(5)).toHaveAttribute("tabindex", "-1");
  });

  it("leaves the focus where it went meanwhile", async () => {
    const scrollToIndex = vi.fn();
    const { row, button, after, rerender } = await mount({
      drawn: [5, 6, 7, 8, 9],
      scrollToIndex,
    });
    row(5).element().focus();
    await userEvent.keyboard("{ArrowUp}");
    expect(scrollToIndex).toHaveBeenCalledWith(4);
    // Before the row is drawn, the reader clicks elsewhere.
    await userEvent.click(after);
    expect(active()).toBe(after.element());
    await rerender({ drawn: [4, 5, 6, 7, 8, 9] });
    await expect.element(button(4)).toHaveAttribute("tabindex", "-1");
    expect(active()).toBe(after.element());
  });
});

describe("message list keys: what the components change (GEL-438)", () => {
  it("takes a control its component takes out of the Tab order out of the arrow keys too", async () => {
    const { row, button, rerender } = await mount({
      drawn: [0, 1, 2],
      scrollToIndex: () => {},
    });
    row(1).element().focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(button(1).element());
    await userEvent.keyboard("{ArrowLeft}");
    expect(active()).toBe(row(1).element());
    // The component sets the value the list had written there.
    await rerender({ untabbable: 1 });
    await expect.element(button(1)).toHaveAttribute("tabindex", "-1");
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(row(1).element());
  });

  it("moves the stop off a control its component hides", async () => {
    const { row, button, before, after, rerender } = await mount({
      drawn: [0, 1, 2],
      scrollToIndex: () => {},
    });
    row(1).element().focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe(button(1).element());
    await userEvent.click(after);
    await rerender({ hidden: 1 });
    await expect.element(button(1)).not.toBeVisible();
    // Still one stop in the list, on the row the hidden one was in.
    before.element().focus();
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(row(1).element());
    await userEvent.keyboard("{Tab}");
    expect(active()).toBe(after.element());
  });
});
