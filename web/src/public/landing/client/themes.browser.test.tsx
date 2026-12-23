// Picking a theme on the landing page (Features.tsx) recolours the page and
// the pictured app; every swatch goes on showing its own theme.
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, onTestFinished } from "vitest";
import { page, userEvent } from "vitest/browser";

import "../../public.css";
import "../landing.css";
import { builtinTheme } from "../../../theme/presets.ts";
import { landingTextsIn } from "../../text.ts";
import { themesCss } from "../../themes.ts";
import { Themes } from "../Features.tsx";
import { themes } from "./themes.ts";

const rgb = (hex: string) =>
  `rgb(${[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;
const panelOf = (id: string) => rgb(builtinTheme(id).colors.panel);
const background = (selector: string) =>
  getComputedStyle(document.querySelector(selector)!).backgroundColor;
/** The sidebar strip of every swatch, by theme. */
const strips = () =>
  Object.fromEntries(
    [...document.querySelectorAll<HTMLElement>(".lp-swatch")].map((swatch) => [
      swatch.dataset.theme,
      getComputedStyle(swatch.querySelector("i")!).background,
    ]),
  );

beforeEach(() => {
  const style = document.createElement("style");
  style.textContent = themesCss();
  document.head.append(style);
  document.body.innerHTML = renderToStaticMarkup(
    <Themes locale="en" text={landingTextsIn("en")} />,
  );
  themes();
  onTestFinished(() => {
    style.remove();
    document.body.replaceChildren();
    delete document.documentElement.dataset.theme;
    localStorage.removeItem("gelabber.landing.theme");
  });
});

describe("the themes on the landing page", () => {
  it("keeps every swatch in its own colours when a theme with dark sidebars is picked", async () => {
    const before = strips();
    const swatch = page.getByRole("button", {
      name: /Gelabber Light with dark sidebars/,
    });
    await userEvent.click(swatch);
    await expect.element(swatch).toHaveAttribute("aria-pressed", "true");

    expect(strips()).toEqual(before);
    for (const id of ["light", "nord", "light-dark-sidebars"])
      expect(background(`.lp-swatch[data-theme="${id}"] i`), id).toBe(
        panelOf(id),
      );
    // The pictured app takes the theme over, its sidebars with their own text.
    const sidebar = getComputedStyle(document.querySelector(".ga-side")!);
    const { panel, sidebarText } = builtinTheme("light-dark-sidebars").colors;
    expect(sidebar.backgroundColor).toBe(rgb(panel));
    expect(sidebar.color).toBe(rgb(sidebarText!));
  });
});
