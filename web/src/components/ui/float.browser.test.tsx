// What floats, measured in a browser: its rows and lines run from edge to
// edge, and it moves for a moment only (design of GEL-962, GEL-919).
import { useRef, useState } from "react";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import { flushSync } from "react-dom";
import { createRoot, type Root } from "react-dom/client";

import { Modal } from "../Modal.tsx";
import { ChoiceRow, Choices } from "./ChoiceRow.tsx";
import { Popover } from "./Popover.tsx";
import { Strip } from "./Strip.tsx";
import "../../index.css";
import "../shell.css";

let root: Root | null = null;
const host = document.createElement("div");

function show(node: React.ReactNode) {
  document.body.append(host);
  root = createRoot(host);
  flushSync(() => root!.render(node));
}

afterEach(() => {
  root?.unmount();
  host.remove();
  document.documentElement.removeAttribute("data-reduced-motion");
});

const LEVELS = ["Alle", "Nur Erwähnungen", "Nichts"];

function Question() {
  const [level, setLevel] = useState(LEVELS[0]);
  const [time, setTime] = useState("1");
  return (
    <Modal open onClose={() => {}} title="Mitteilungen" about="allgemein">
      <Choices legend="Stufe" legendHidden>
        {LEVELS.map((label) => (
          <ChoiceRow
            key={label}
            name="level"
            label={label}
            checked={level === label}
            onChange={() => setLevel(label)}
          />
        ))}
      </Choices>
      <Strip
        label="Stummschalten"
        value={time}
        onChange={setTime}
        options={Array.from({ length: 9 }, (_, i) => ({
          value: String(i + 1),
          label: `${i + 1} Stunden`,
        }))}
      />
    </Modal>
  );
}

it("runs the choices of a dialog from edge to edge and marks the chosen one", async () => {
  await page.viewport(1280, 720);
  document.documentElement.dataset.reducedMotion = "true";
  show(<Question />);
  const dialog = document.querySelector("dialog")!;
  const inside = dialog.clientWidth;
  const rows = [...dialog.querySelectorAll<HTMLElement>(".ui-choice")];
  expect(rows).toHaveLength(3);
  for (const row of rows) expect(row.offsetWidth).toBe(inside);
  await page.getByRole("radio", { name: "Nichts" }).click();
  const marked = rows.map(
    (row) =>
      getComputedStyle(row.querySelector(".ui-choice__check")!).visibility,
  );
  expect(marked).toEqual(["hidden", "hidden", "visible"]);
  await expect
    .element(page.getByRole("dialog", { name: "Mitteilungen allgemein" }))
    .toBeVisible();
});

it("keeps every value of a strip inside a narrow dialog", async () => {
  await page.viewport(480, 360);
  document.documentElement.dataset.reducedMotion = "true";
  show(<Question />);
  const strip = document.querySelector(".ui-strip")!.getBoundingClientRect();
  for (const cell of document.querySelectorAll(".ui-strip > button")) {
    const box = cell.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(strip.left);
    expect(box.right).toBeLessThanOrEqual(strip.right + 0.5);
  }
});

function Menu() {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(true);
  return (
    <>
      <button ref={anchor}>Mehr</button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label="Mehr"
        role="menu"
      >
        <button type="button" role="menuitem" className="shell-menu-item">
          Antworten
        </button>
      </Popover>
    </>
  );
}

it("comes from its anchor in 120 ms, and stands at once with less motion", async () => {
  await page.viewport(1280, 720);
  show(<Menu />);
  const menu = document.querySelector<HTMLElement>(".ui-popover")!;
  const moving = menu.getAnimations();
  expect(moving.map((a) => a.effect!.getComputedTiming().duration)).toEqual(
    moving.map(() => 120),
  );
  expect(moving.length).toBeGreaterThan(0);
  for (const animation of moving) {
    animation.pause();
    animation.currentTime = 40;
  }
  const middle = Number(getComputedStyle(menu).opacity);
  expect(middle).toBeGreaterThan(0);
  expect(middle).toBeLessThan(1);
  const item = menu.querySelector<HTMLElement>(".shell-menu-item")!;
  expect(item.offsetWidth).toBe(menu.clientWidth);
  root!.unmount();

  document.documentElement.dataset.reducedMotion = "true";
  show(<Menu />);
  const still = document.querySelector<HTMLElement>(".ui-popover")!;
  expect(getComputedStyle(still).opacity).toBe("1");
});
