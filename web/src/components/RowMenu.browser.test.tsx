// What heads a row's menu (GEL-508, F24): a touch screen has no tooltip,
// so the menu a held finger opens starts with what the tooltip would say,
// above its entries and not one of them.
import { useRef, type ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import { RowMenu } from "./RowMenu.tsx";

function Menu({ intro }: { intro?: ReactNode }) {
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
});
