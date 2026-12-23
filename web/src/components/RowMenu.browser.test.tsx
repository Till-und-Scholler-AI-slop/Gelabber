// What heads a row's menu (GEL-508, F24): a touch screen has no tooltip,
// so the menu a held finger opens starts with what the tooltip would say,
// above its entries and not one of them.
import { useRef, type ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { RowMenu } from "./RowMenu.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { typed } from "./shortcutSheet.testing.ts";

function Menu({ intro, more = [] }: { intro?: ReactNode; more?: MenuEntry[] }) {
  const anchor = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button ref={anchor} type="button">
        Wohnzimmer
      </button>
      <RowMenu
        open
        onClose={() => undefined}
        anchor={anchor}
        label="Wohnzimmer"
        intro={intro}
        entries={[
          { kind: "item", label: "Als gelesen markieren", onSelect: () => {} },
          { kind: "item", label: "Stummschalten", onSelect: () => {} },
          ...more,
        ]}
      />
    </>
  );
}

describe("a row's menu", () => {
  it("shows its intro above the entries, not as one of them", async () => {
    const screen = await render(<Menu intro={<span>Im Sprachkanal</span>} />);
    const menu = screen.getByRole("menu").element();
    const intro = menu.querySelector(".shell-row-menu-intro");
    expect(intro?.textContent).toBe("Im Sprachkanal");
    // A screen reader heard it on the row already.
    expect(intro?.getAttribute("aria-hidden")).toBe("true");
    const items = [...menu.querySelectorAll('[role="menuitem"]')];
    expect(items.map((item) => item.textContent)).toEqual([
      "Als gelesen markieren",
      "Stummschalten",
    ]);
    expect(
      intro!.compareDocumentPosition(items[0]!) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(intro!.querySelector("button, a, [tabindex]")).toBeNull();
  });

  it("starts with its entries without one", async () => {
    const screen = await render(<Menu />);
    const menu = screen.getByRole("menu").element();
    expect(menu.querySelector(".shell-row-menu-intro")).toBeNull();
    expect(menu.querySelectorAll('[role="menuitem"]')).toHaveLength(2);
  });

  it("is moved through and its submenu opened with the keys of the sheet", async () => {
    const screen = await render(
      <Menu
        more={[
          {
            kind: "submenu",
            label: "Benachrichtigungen",
            entries: [{ kind: "item", label: "Alle", onSelect: () => {} }],
          },
        ]}
      />,
    );
    const entry = (name: string) => screen.getByRole("menuitem", { name });
    await expect.element(entry("Als gelesen markieren")).toHaveFocus();
    await userEvent.keyboard(typed("entry", 1));
    await expect.element(entry("Stummschalten")).toHaveFocus();
    await userEvent.keyboard(typed("entry", 0));
    await expect.element(entry("Als gelesen markieren")).toHaveFocus();
    await userEvent.keyboard(typed("entryEnds", 1));
    await expect.element(entry("Benachrichtigungen")).toHaveFocus();
    await userEvent.keyboard(typed("entrySide", 1));
    await expect.element(entry("Alle")).toHaveFocus();
    await userEvent.keyboard(typed("entrySide", 0));
    await expect.element(entry("Benachrichtigungen")).toHaveFocus();
    await userEvent.keyboard(typed("entryEnds", 0));
    await expect.element(entry("Als gelesen markieren")).toHaveFocus();
  });

  it("keeps a submenu the mouse opened by resting on it open when it is clicked, and closes it with the next click", async () => {
    const screen = await render(
      <Menu
        more={[
          {
            kind: "submenu",
            label: "Benachrichtigungen",
            entries: [{ kind: "item", label: "Alle", onSelect: () => {} }],
          },
        ]}
      />,
    );
    const opener = screen.getByRole("menuitem", { name: "Benachrichtigungen" });
    const inside = screen.getByRole("menuitem", { name: "Alle" });
    await userEvent.hover(opener);
    await expect.element(inside).toBeVisible();
    await userEvent.click(opener);
    expect(inside.query()).not.toBeNull();
    await userEvent.click(opener);
    expect(inside.query()).toBeNull();
  });
});
