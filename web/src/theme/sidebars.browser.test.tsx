import { afterEach, describe, expect, it } from "vitest";

import "../index.css";
import {
  chatPalette,
  contrast,
  derivedColors,
  sidebarPalette,
  withSidebarColors,
  type ThemeDefinition,
} from "./model.ts";
import { builtinTheme } from "./presets.ts";
import { applyDefinition } from "./theme.ts";

// A dark page with light sidebars: its green does not show on them.
const dark = withSidebarColors(builtinTheme("dark"), true);
const theme: ThemeDefinition = {
  ...dark,
  colors: {
    ...dark.colors,
    panel: "#f4f0e9",
    rail: "#ece7df",
    sidebarText: "#252829",
    sidebarMuted: "#5c646b",
  },
};

const rgb = (hex: string) =>
  `rgb(${[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;

describe("sidebars with their own text", () => {
  afterEach(() => {
    document.body.replaceChildren();
    applyDefinition(builtinTheme("dark"));
  });

  it("rings who speaks in the green of the place it is drawn in", () => {
    applyDefinition(theme);
    document.body.innerHTML = `
      <span id="page" class="gel-avatar is-speaking"></span>
      <div class="channel-sidebar">
        <span id="sidebar" class="gel-avatar is-speaking"></span>
        <div class="shell-menu ui-float">
          <span id="menu" class="gel-avatar is-speaking"></span>
        </div>
      </div>`;
    const ring = (id: string) =>
      getComputedStyle(document.getElementById(id)!).boxShadow;
    const page = derivedColors(chatPalette(theme)).online;
    const sidebar = derivedColors(sidebarPalette(theme)!).online;
    expect(contrast(sidebar, theme.colors.panel)).toBeGreaterThanOrEqual(3);
    expect(ring("sidebar")).toContain(rgb(sidebar));
    expect(ring("page")).toContain(rgb(page));
    expect(ring("menu")).toContain(rgb(page));
  });
});
