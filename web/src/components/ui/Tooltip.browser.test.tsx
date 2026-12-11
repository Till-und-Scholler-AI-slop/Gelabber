// What Esc does while a tooltip shows for the keyboard focus (GEL-524).
import { afterEach, describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useTooltip } from "./Tooltip.tsx";

function Control() {
  const { trigger, tooltip } = useTooltip({ label: "Stummschalten" });
  return (
    <>
      <button type="button" {...trigger}>
        Mikrofon
      </button>
      {tooltip}
    </>
  );
}

const tooltip = () => document.querySelector(".ui-tooltip")?.textContent;

/** Whether the last key press was used up before it reached the window. */
let usedUp: boolean | null = null;
const record = (event: KeyboardEvent) => {
  usedUp = event.defaultPrevented;
};
window.addEventListener("keydown", record);
afterEach(() => {
  usedUp = null;
});

describe("Esc on a control whose tooltip the focus shows", () => {
  it("puts the tooltip away, and that is all it does on the page", async () => {
    const screen = await render(
      <>
        <button type="button">davor</button>
        <Control />
      </>,
    );
    // The pointer rests elsewhere. A test file before this one may have left
    // it where "Mikrofon" now is, and a pointer resting on the control makes
    // the tooltip one whose Esc goes on to the page (GEL-551).
    await userEvent.hover(screen.getByRole("button", { name: "davor" }));
    (document.querySelector("button") as HTMLElement).focus();
    await userEvent.keyboard("{Tab}");
    await expect.poll(tooltip).toBe("Stummschalten");
    await userEvent.keyboard("{Escape}");
    await expect.poll(tooltip).toBeUndefined();
    expect(usedUp).toBe(true);
  });

  it("closes the modal dialog the control is in, the tooltip with it", async () => {
    await render(
      <dialog>
        <button type="button">davor</button>
        <Control />
      </dialog>,
    );
    const dialog = document.querySelector("dialog")!;
    dialog.showModal();
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.textContent).toBe("Mikrofon");
    await expect.poll(tooltip).toBe("Stummschalten");
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => dialog.open).toBe(false);
    expect(tooltip()).toBeUndefined();
  });
});
