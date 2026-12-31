// A long list to pick from (GEL-1070): only the rows near the view are in the
// page, and keys, scrolling, typing and picking reach every option.
import { useState } from "react";
import { describe, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { Picker, type PickerOption } from "./Picker.tsx";

const people = (count: number): PickerOption<number>[] =>
  Array.from({ length: count }, (_, index) => ({
    id: `p${index}`,
    value: index,
    label: `Person ${index}`,
    // Rows of two heights, as in "Neue Nachricht".
    note: index % 3 === 0 ? "Beginnt als Anfrage" : null,
    icon: <b />,
  }));

function Harness({
  count,
  onPick,
}: {
  count: number;
  onPick: (value: number) => void;
}) {
  const [query, setQuery] = useState("");
  const [all] = useState(() => people(count));
  return (
    <Picker
      label="Personen"
      placeholder="Suchen"
      query={query}
      onQuery={setQuery}
      options={all.filter((one) => one.label.includes(query))}
      onPick={(one) => onPick(one.value)}
      empty="Niemand"
      autoFocus
    />
  );
}

const field = page.getByRole("combobox", { name: "Personen" });
const list = page.getByRole("listbox", { name: "Personen" });
const person = (index: number) =>
  page.getByRole("option", { name: new RegExp(`^Person ${index}\\b`) });
const drawn = () => list.element().querySelectorAll('[role="option"]').length;
const highestDrawn = () =>
  [...list.element().querySelectorAll(".shell-picker-label")].at(-1)!
    .textContent;
/** The option the field points at, if it is wholly within the list's view. */
const highlighted = () => {
  const id = field.element().getAttribute("aria-activedescendant");
  const row = id ? document.getElementById(id) : null;
  if (!row?.classList.contains("is-active")) return null;
  const view = list.element().getBoundingClientRect();
  const at = row.getBoundingClientRect();
  return at.top >= view.top - 1 && at.bottom <= view.bottom + 1
    ? row.querySelector(".shell-picker-label")!.textContent
    : null;
};

/** The list measures the rows it drew and draws again within these. */
async function frames(count: number) {
  for (let left = count; left > 0; left--)
    await new Promise((resolve) => requestAnimationFrame(resolve));
}

async function open(count: number) {
  const onPick = vi.fn();
  await render(<Harness count={count} onPick={onPick} />);
  await expect.element(person(0)).toBeVisible();
  return onPick;
}

describe("a picker with 1,000 options", () => {
  it("draws the rows near the view and says how many there are", async () => {
    await open(1000);
    expect(drawn()).toBeLessThan(60);
    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("1.000 Treffer");
    await expect.element(person(1)).toHaveAttribute("aria-setsize", "1000");
    await expect.element(person(1)).toHaveAttribute("aria-posinset", "2");
  });

  it("reaches options not drawn yet with the arrow keys, and picks with Enter", async () => {
    const onPick = await open(1000);
    await userEvent.keyboard("{ArrowDown>150/}");
    await expect.poll(highlighted).toBe("Person 150");
    await userEvent.keyboard("{ArrowUp>3/}");
    await expect.poll(highlighted).toBe("Person 147");
    await expect.element(field).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(onPick).toHaveBeenCalledExactlyOnceWith(147);
  });

  it("scrolls to the last option, which a click picks", async () => {
    const onPick = await open(1000);
    const element = list.element();
    // Rows on the way may be higher than guessed, which moves the end.
    await expect
      .poll(() => {
        element.scrollTop = element.scrollHeight;
        return highestDrawn();
      })
      .toBe("Person 999");
    await expect.element(person(999)).toBeInViewport({ ratio: 1 });
    expect(drawn()).toBeLessThan(60);
    await person(999).click();
    expect(onPick).toHaveBeenCalledExactlyOnceWith(999);
    await expect.element(field).toHaveFocus();
  });

  it("goes back to the highlighted option from anywhere in the list", async () => {
    await open(1000);
    await userEvent.keyboard("{ArrowDown>5/}");
    list.element().scrollTop = 20_000;
    await expect.element(person(550)).toBeInTheDocument();
    expect(field.element().getAttribute("aria-activedescendant")).toBe(
      person(5).element().id,
    );
    await userEvent.keyboard("{ArrowDown}");
    await expect.poll(highlighted).toBe("Person 6");
  });

  // Rows are seldom whole pixels high, and the rows above one add up.
  it("shows the highlighted option in full among rows of 46.8 pixels", async () => {
    const style = document.createElement("style");
    style.textContent =
      ".shell-picker-label { line-height: 24px } .shell-picker-note { line-height: 16.8px }";
    document.head.append(style);
    onTestFinished(() => style.remove());
    await open(1000);
    await userEvent.keyboard("{ArrowDown>120/}");
    await expect.poll(highlighted).toBe("Person 120");
    for (const top of [8_000, 16_000, 24_000, 40_000]) {
      list.element().scrollTop = top;
      await frames(3);
    }
    await userEvent.keyboard("{ArrowDown}");
    await frames(5);
    expect(highlighted()).toBe("Person 121");
    await userEvent.keyboard("{ArrowUp>40/}");
    await frames(5);
    expect(highlighted()).toBe("Person 81");
  });

  it("is as long in a dialog that opens after the list is there", async () => {
    await render(
      <dialog>
        <Harness count={1000} onPick={() => {}} />
      </dialog>,
    );
    await frames(3);
    document.querySelector("dialog")!.showModal();
    await expect.element(person(0)).toBeVisible();
    await expect
      .poll(() => list.element().scrollHeight)
      .toBeGreaterThan(34_000);
    expect(drawn()).toBeLessThan(60);
    list.element().scrollTop = 20_000;
    await expect.element(person(550)).toBeInTheDocument();
  });

  it("starts at the first match as one types", async () => {
    const onPick = await open(1000);
    list.element().scrollTop = 20_000;
    await userEvent.type(field, "99");
    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("19 Treffer");
    expect(drawn()).toBe(19);
    await expect.poll(highlighted).toBe("Person 99");
    await userEvent.keyboard("{Enter}");
    expect(onPick).toHaveBeenCalledExactlyOnceWith(99);
    await userEvent.clear(field);
    await expect.poll(highlighted).toBe("Person 0");
    expect(drawn()).toBeLessThan(60);
  });
});

it("draws every option of a short list", async () => {
  await open(100);
  expect(drawn()).toBe(100);
});
