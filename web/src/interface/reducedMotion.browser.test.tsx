// "Bewegung reduzieren" against the system's setting (GEL-252), in the
// stylesheets and in scripts.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { InterfacePreferences } from "./InterfacePreferences.tsx";
import { useInterfacePreferences } from "./preferences.ts";
import { useReducedMotion } from "./useReducedMotion.ts";

import "../index.css";

function Page() {
  return (
    <>
      <InterfacePreferences />
      <output>{useReducedMotion() ? "still" : "moving"}</output>
      <div className="server-tile-placeholder" />
    </>
  );
}

/** The system's setting. Chromium's own emulation tells a page of a change
 * only with its next frame, which a page beside others may not get soon. */
class SystemMotion extends EventTarget {
  matches = false;
  set(reduces: boolean) {
    this.matches = reduces;
    this.dispatchEvent(new Event("change"));
  }
}
const system = new SystemMotion();

beforeEach(() => {
  const { matchMedia } = window;
  vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    query === "(prefers-reduced-motion: reduce)"
      ? (system as unknown as MediaQueryList)
      : matchMedia.call(window, query),
  );
});

const stylesheets = () =>
  getComputedStyle(document.querySelector(".server-tile-placeholder")!)
    .animationName === "none"
    ? "still"
    : "moving";

afterEach(() => {
  useInterfacePreferences.getState().patch({ motion: "system" });
  system.set(false);
  vi.restoreAllMocks();
});

describe("reduced motion", () => {
  it.each([
    { motion: "system", calm: "still", lively: "moving" },
    { motion: "reduce", calm: "still", lively: "still" },
    { motion: "full", calm: "moving", lively: "moving" },
  ] as const)(
    "with $motion is $calm where the system reduces, else $lively",
    async ({ motion, calm, lively }) => {
      useInterfacePreferences.getState().patch({ motion });
      system.set(true);
      const screen = await render(<Page />);
      const scripts = screen.getByRole("status");
      await expect.element(scripts).toHaveTextContent(calm);
      expect(stylesheets()).toBe(calm);

      // The system's setting changes while the page is open.
      system.set(false);
      await expect.element(scripts).toHaveTextContent(lively);
      expect(stylesheets()).toBe(lively);
    },
  );
});
