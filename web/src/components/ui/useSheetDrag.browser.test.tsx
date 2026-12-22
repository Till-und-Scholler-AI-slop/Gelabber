// Bottom sheets close when their handle or title is dragged down (GEL-341).
import { useRef, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../../index.css";
import { ConfirmHost } from "../ConfirmHost.tsx";
import { confirmAction } from "../confirm.ts";
import { Modal } from "../Modal.tsx";
import { finger } from "../touch.testing.ts";
import { Popover } from "./Popover.tsx";

beforeEach(() => page.viewport(390, 700));
afterEach(() => page.viewport(1280, 800));

const filler = <div style={{ height: 400 }}>Inhalt</div>;

function Menu() {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button ref={anchor} type="button" onClick={() => setOpen(true)}>
        Öffnen
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label="Aktionen"
      >
        {filler}
      </Popover>
    </>
  );
}

function Dialog({ dirty = false }: { dirty?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Öffnen
      </button>
      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title="Aktionen"
        dirty={dirty}
      >
        {filler}
      </Modal>
      <ConfirmHost />
    </>
  );
}

const sheet = page.getByRole("dialog", { name: "Aktionen" });
const opener = page.getByRole("button", { name: "Öffnen" });
const part = (selector: string) => sheet.element().querySelector(selector)!;
const top = () => Math.round(sheet.element().getBoundingClientRect().top);

/** Opens it and waits until it stands; returns where. */
async function open() {
  await userEvent.click(opener);
  await expect.element(sheet).toBeVisible();
  await Promise.all(
    sheet
      .element()
      .getAnimations()
      .map((animation) => animation.finished),
  );
  return top();
}

/** Drags slowly enough to be no flick: it rests before it lets go. */
async function drag(target: Element, dy: number) {
  const touch = finger(target);
  touch.down();
  touch.move(0, dy / 2);
  touch.move(0, dy);
  await new Promise((done) => setTimeout(done, 150));
  return touch;
}

// Synthetic pointers cannot be captured.
beforeEach(() => {
  vi.spyOn(Element.prototype, "setPointerCapture").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe.each([
  ["a menu's sheet", <Menu key="menu" />, ".ui-sheet__title"],
  ["a dialog as a sheet", <Dialog key="dialog" />, ".gel-modal__header"],
])("%s", (_, element, title) => {
  it.each([".ui-sheet__grip", title])(
    "follows a finger on %s and closes; focus goes back",
    async (handle) => {
      await render(element);
      const rest = await open();
      const touch = await drag(part(handle), 140);
      expect(top()).toBe(rest + 140);
      touch.up();
      await expect.element(sheet).not.toBeInTheDocument();
      expect(document.activeElement).toBe(opener.element());
    },
  );

  it("goes back up when it is let go early", async () => {
    await render(element);
    const rest = await open();
    (await drag(part(".ui-sheet__grip"), 60)).up();
    await expect.poll(top).toBe(rest);
    await expect.element(sheet).toBeVisible();
  });

  it("closes with a flick", async () => {
    await render(element);
    await open();
    const touch = finger(part(".ui-sheet__grip"));
    touch.down();
    touch.move(0, 15);
    await new Promise((done) => setTimeout(done, 20));
    touch.move(0, 50);
    touch.up();
    await expect.element(sheet).not.toBeInTheDocument();
  });

  it("does not move by its content", async () => {
    await render(element);
    const rest = await open();
    const touch = await drag(page.getByText("Inhalt").element(), 200);
    expect(top()).toBe(rest);
    touch.up();
    await expect.element(sheet).toBeVisible();
  });

  it("opens in its place again after Esc closed it under the finger", async () => {
    await render(element);
    const rest = await open();
    await drag(part(".ui-sheet__grip"), 100);
    await userEvent.keyboard("{Escape}");
    await expect.element(sheet).not.toBeInTheDocument();
    expect(await open()).toBe(rest);
  });
});

describe("a dialog as a sheet", () => {
  it("asks first with unsaved input, and stays in its place on „Abbrechen“", async () => {
    await render(<Dialog dirty />);
    const rest = await open();
    (await drag(part(".ui-sheet__grip"), 200)).up();
    const question = page.getByRole("alertdialog");
    await expect.element(question).toBeVisible();
    await userEvent.click(question.getByRole("button", { name: "Abbrechen" }));
    await expect.element(question).not.toBeInTheDocument();
    await expect.poll(top).toBe(rest);
    await expect.element(sheet).toBeVisible();
  });

  it("dragging a question away counts as „Abbrechen“", async () => {
    await render(<ConfirmHost />);
    const answer = confirmAction({ title: "Löschen?", confirmLabel: "Ja" });
    const question = page.getByRole("alertdialog");
    await expect.element(question).toBeVisible();
    (
      await drag(question.element().querySelector(".ui-sheet__grip")!, 200)
    ).up();
    expect(await answer).toBe(false);
  });

  it("has no handle as a card on a wide screen, and stays put", async () => {
    await page.viewport(1280, 800);
    await render(<Dialog />);
    const rest = await open();
    expect(part(".ui-sheet__grip").getClientRects()).toHaveLength(0);
    const touch = await drag(part(".gel-modal__header"), 200);
    expect(top()).toBe(rest);
    touch.up();
    await expect.element(sheet).toBeVisible();
  });
});
