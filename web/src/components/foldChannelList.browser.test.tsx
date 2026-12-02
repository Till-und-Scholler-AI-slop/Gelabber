import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ChannelListToggle } from "./SidebarEdge.tsx";
import { setChannelListCollapsed, sidebarLayout } from "./sidebarLayout.ts";
import { foldChannelList } from "./useShellShortcuts.ts";

function Workspace() {
  return (
    <div>
      <nav id="nav" className="workspace-navigation">
        <a href="#general">general</a>
      </nav>
      <ChannelListToggle controls="nav" />
    </div>
  );
}

describe("Strg+Alt+S folds the channel list (GEL-89)", () => {
  beforeEach(async () => {
    await page.viewport(1280, 800);
    setChannelListCollapsed(false);
  });
  afterEach(() => {
    document.documentElement.removeAttribute("data-kino");
    setChannelListCollapsed(false);
  });

  it("folds and unfolds the list on a wide screen", async () => {
    await render(<Workspace />);
    foldChannelList();
    expect(sidebarLayout().collapsed).toBe(true);
    await expect
      .element(page.getByRole("button", { name: "Kanalliste" }))
      .toHaveAttribute("aria-expanded", "false");
    foldChannelList();
    expect(sidebarLayout().collapsed).toBe(false);
  });

  it("hands the focus from the list to its button", async () => {
    await render(<Workspace />);
    (document.querySelector("#nav a") as HTMLElement).focus();
    foldChannelList();
    await expect
      .element(page.getByRole("button", { name: "Kanalliste" }))
      .toHaveFocus();
  });

  it("leaves the drawer of a narrow window alone", async () => {
    await page.viewport(390, 844);
    await render(<Workspace />);
    foldChannelList();
    expect(sidebarLayout().collapsed).toBe(false);
  });

  it("does nothing in Kino", async () => {
    document.documentElement.setAttribute("data-kino", "");
    await render(<Workspace />);
    foldChannelList();
    expect(sidebarLayout().collapsed).toBe(false);
  });
});
