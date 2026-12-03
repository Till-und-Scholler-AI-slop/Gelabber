import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
  useBlocker,
} from "@tanstack/react-router";
import { useRef } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useMenuDetails } from "../components/menuDetails.ts";
import { SettingsCloseButton } from "./SettingsClose.tsx";
import { recordSettingsOrigin } from "./settingsClose.ts";

/** The route's "discard?" question: whether it keeps the page. */
const blocked = { current: false };
const asked = vi.fn(() => blocked.current);

function SettingsProbe() {
  const menu = useMenuDetails();
  const dialog = useRef<HTMLDialogElement>(null);
  useBlocker({ shouldBlockFn: asked, enableBeforeUnload: false });
  return (
    <>
      <SettingsCloseButton fallback="/chat" />
      <input aria-label="Feld" />
      <select aria-label="Auswahl">
        <option>Eins</option>
      </select>
      <button type="button" onClick={() => dialog.current?.showModal()}>
        Dialog öffnen
      </button>
      <dialog ref={dialog} aria-label="Frage">
        <button type="button">Ja</button>
      </dialog>
      <details ref={menu}>
        <summary>Menü</summary>
        <button type="button">Eintrag</button>
      </details>
    </>
  );
}

async function settings() {
  const root = createRootRoute();
  const text = (path: string, content: string) =>
    createRoute({
      getParentRoute: () => root,
      path,
      component: () => <p>{content}</p>,
    });
  const router = createRouter({
    routeTree: root.addChildren([
      text("/chat", "Kanal"),
      text("/other", "Anderswo"),
      createRoute({
        getParentRoute: () => root,
        path: "/settings",
        component: SettingsProbe,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/settings"] }),
  });
  const navigate = vi.spyOn(router, "navigate");
  await render(<RouterProvider router={router as never} />);
  await expect.element(page.getByLabelText("Feld")).toBeVisible();
  const path = () => router.state.location.pathname;
  return {
    path,
    /** Presses Esc. Settings call the router while the key is handled, so
     * a press that was not theirs is known once it returns. */
    escapeStays: async () => {
      await userEvent.keyboard("{Escape}");
      expect(navigate).not.toHaveBeenCalled();
      expect(path()).toBe("/settings");
    },
    escapeLeadsTo: async (to: string) => {
      await userEvent.keyboard("{Escape}");
      await expect.poll(path).toBe(to);
    },
  };
}

describe("closing settings", () => {
  beforeEach(() => {
    recordSettingsOrigin("/login", "/login");
    blocked.current = false;
    asked.mockClear();
  });

  it("the button returns to the fallback without an origin", async () => {
    const { path } = await settings();
    await page.getByRole("button", { name: "Einstellungen schließen" }).click();
    await expect.poll(path).toBe("/chat");
  });

  it("Esc returns to where settings were opened from", async () => {
    const { escapeLeadsTo } = await settings();
    // A workspace page's path, with this router's page as its address.
    recordSettingsOrigin("/d", "/other");
    await escapeLeadsTo("/other");
  });

  it("Esc closes from a focused text field", async () => {
    const { escapeLeadsTo } = await settings();
    await page.getByLabelText("Feld").click();
    await escapeLeadsTo("/chat");
  });

  it("Esc belongs to an open dialog", async () => {
    const { escapeStays, escapeLeadsTo } = await settings();
    await page.getByRole("button", { name: "Dialog öffnen" }).click();
    const dialog = document.querySelector("dialog")!;
    expect(dialog.matches(":modal")).toBe(true);
    await escapeStays();
    await expect.poll(() => dialog.open).toBe(false);
    await escapeLeadsTo("/chat");
  });

  it("Esc closes an open menu first, and the settings with the next press", async () => {
    const { escapeStays, escapeLeadsTo } = await settings();
    await page.getByText("Menü").click();
    const menu = document.querySelector("details")!;
    expect(menu.open).toBe(true);
    await escapeStays();
    expect(menu.open).toBe(false);
    await escapeLeadsTo("/chat");
  });

  it("yields when a listener registered later handles Esc", async () => {
    const { escapeStays, escapeLeadsTo } = await settings();
    window.addEventListener(
      "keydown",
      (event) => event.key === "Escape" && event.preventDefault(),
      { once: true },
    );
    await escapeStays();
    await escapeLeadsTo("/chat");
  });

  it("does not close from a focused select", async () => {
    const { escapeStays } = await settings();
    page.getByLabelText("Auswahl").element().focus();
    await escapeStays();
  });

  it("asks the route's blocker before leaving", async () => {
    const { path, escapeLeadsTo } = await settings();
    blocked.current = true;
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => asked.mock.calls.length).toBe(1);
    expect(path()).toBe("/settings");
    blocked.current = false;
    await escapeLeadsTo("/chat");
    expect(asked).toHaveBeenCalledTimes(2);
  });
});
