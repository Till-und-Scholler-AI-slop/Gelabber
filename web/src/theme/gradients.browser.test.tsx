import { afterEach, expect, it } from "vitest";

import "../index.css";
import "../components/chat.css";
import { withGradient } from "./model.ts";
import { builtinTheme } from "./presets.ts";
import { applyDefinition } from "./theme.ts";

afterEach(() => {
  document.body.replaceChildren();
  applyDefinition(builtinTheme("dark"));
});

const page = `
  <div class="app-shell">
    <dialog open class="workspace-drawer"><div class="channel-sidebar"></div></dialog>
    <div class="lr-message-pane"><button class="lr-composer-send"></button></div>
  </div>`;
const look = (selector: string) => {
  const { backgroundImage, backgroundColor } = getComputedStyle(
    document.querySelector(selector)!,
  );
  return [backgroundImage, backgroundColor];
};

// GEL-229: one gradient behind the whole page, not one anew on each surface.
it("draws the page's gradient once, under the surfaces on it", () => {
  document.body.innerHTML = page;
  const theme = withGradient(builtinTheme("dark"), "background", {
    to: "#202a38",
    angle: 135,
  });
  applyDefinition(theme);
  expect(look(".app-shell")[0]).toBe(
    "linear-gradient(135deg, rgb(23, 25, 26), rgb(32, 42, 56))",
  );
  expect(look(".lr-message-pane")).toEqual(["none", "rgba(0, 0, 0, 0)"]);
  expect(look(".channel-sidebar")).toEqual(["none", "rgb(29, 32, 33)"]);
  // The surfaces on the page are transparent: a shadow would lie on them.
  const drawer = document.querySelector(".workspace-drawer")!;
  expect(getComputedStyle(drawer).boxShadow).toBe("none");

  applyDefinition(builtinTheme("dark"));
  for (const surface of [".app-shell", ".lr-message-pane"])
    expect(look(surface)).toEqual(["none", "rgb(23, 25, 26)"]);
});
