// A large text size in a wide window (GEL-259): the page is zoomed, so it
// has the room of a narrow window, and both the stylesheets and the scripts
// must give it the narrow layout. A media query alone still saw the window.
import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { PHONE_LAYOUT } from "../components/offerPlacement.ts";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { InterfacePreferences } from "./InterfacePreferences.tsx";
import { useInterfacePreferences } from "./preferences.ts";

import "../index.css";

function Layout() {
  const phone = useMediaQuery(PHONE_LAYOUT);
  return (
    <>
      <InterfacePreferences />
      <output>{phone ? "phone" : "wide"}</output>
      {/* Shown only in the narrow layout (index.css). */}
      <span className="lr-channel-title-server">Wohnzimmer</span>
    </>
  );
}

afterEach(async () => {
  useInterfacePreferences.getState().patch({ uiScale: "compact" });
  await page.viewport(1280, 800);
});

describe("a large text size in a wide window", () => {
  it("gets the narrow layout, in the stylesheets and in scripts", async () => {
    await page.viewport(1280, 800);
    const screen = await render(<Layout />);
    const server = document.querySelector(".lr-channel-title-server")!;
    await expect.element(screen.getByText("wide")).toBeInTheDocument();
    expect(getComputedStyle(server).display).toBe("none");

    useInterfacePreferences.getState().patch({ uiScale: "200" });
    await expect.element(screen.getByText("phone")).toBeInTheDocument();
    expect(getComputedStyle(server).display).toBe("block");
  });

  it("is drawn smaller while the window is too narrow for it", async () => {
    await page.viewport(1280, 800);
    useInterfacePreferences.getState().patch({ uiScale: "200" });
    await render(<Layout />);
    const root = document.documentElement;
    expect(root.style.getPropertyValue("--lr-ui-scale")).toBe("2");
    // 600 px at 200 % would leave 300; 175 % leaves 342.
    await page.viewport(600, 800);
    await expect
      .poll(() => root.style.getPropertyValue("--lr-ui-scale"))
      .toBe("1.75");
    await page.viewport(1280, 800);
    await expect
      .poll(() => root.style.getPropertyValue("--lr-ui-scale"))
      .toBe("2");
  });
});
