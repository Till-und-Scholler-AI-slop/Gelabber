// The rail tooltip's and the menu intro's lines with the real styles
// (index.css, shell.css): a long channel name without a break stays inside
// the box (GEL-508, F22).
import { describe, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import "../index.css";
import "./shell.css";

const LONG =
  "Wohnzimmer_mit_einem_sehr_langen_Namen_ohne_jede_Pause_dazwischen";

const fits = (box: Element) => box.scrollWidth <= box.clientWidth;

describe("the rail tooltip's lines", () => {
  it("wrap a long channel name inside the 260px box", async () => {
    await render(
      <div
        className="server-tile-tip"
        style={{ top: 100, left: 40 }}
        data-testid="tip"
      >
        <strong>Wohnzimmer</strong>
        <span className="server-tile-tip-call">
          <svg width="13" height="13" />
          <span>{`${LONG}: Ada, Bo`}</span>
        </span>
        <span className="server-tile-tip-target">{`→ #${LONG}`}</span>
      </div>,
    );
    const tip = document.querySelector(".server-tile-tip")!;
    expect(tip.getBoundingClientRect().width).toBeLessThanOrEqual(260);
    expect(fits(tip)).toBe(true);
    for (const line of tip.querySelectorAll("span"))
      expect(line.getBoundingClientRect().right).toBeLessThanOrEqual(
        tip.getBoundingClientRect().right,
      );
  });

  it("wrap inside the menu's intro as well", async () => {
    await render(
      <div style={{ width: 240 }}>
        <div className="shell-row-menu-intro">
          <span className="server-tile-tip-call">
            <svg width="13" height="13" />
            <span>{`${LONG}: Ada`}</span>
          </span>
        </div>
      </div>,
    );
    const intro = document.querySelector(".shell-row-menu-intro")!;
    expect(fits(intro)).toBe(true);
  });
});
