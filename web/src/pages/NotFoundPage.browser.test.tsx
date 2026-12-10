import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { setLocale } from "../i18n/locale.ts";
import { NotFoundPage } from "./NotFoundPage.tsx";

/** The app at `entries`' last address, which it does not know. */
async function open(entries: string[], title = "Seite nicht gefunden") {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/",
        component: () => <h1>Start</h1>,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/chat",
        component: () => <h1>Kanal</h1>,
      }),
    ]),
    defaultNotFoundComponent: NotFoundPage,
    history: createMemoryHistory({
      initialEntries: entries,
      initialIndex: entries.length - 1,
    }),
  });
  await render(<RouterProvider router={router as never} />);
  await expect
    .element(page.getByRole("heading", { name: title }))
    .toBeVisible();
  return () => router.state.location.pathname;
}

afterEach(() => setLocale("de", { persist: false }));

describe("an address Gelabber does not know (GEL-246)", () => {
  it("says the link may be old or mistyped", async () => {
    await open(["/c/alt"]);
    await expect
      .element(
        page.getByText("Vielleicht ist der Link alt oder vertippt.", {
          exact: false,
        }),
      )
      .toBeVisible();
  });

  it("goes back to where the visitor came from", async () => {
    const path = await open(["/chat", "/c/alt"]);
    await page.getByRole("button", { name: "Zurück" }).click();
    await expect.poll(path).toBe("/chat");
    await expect
      .element(page.getByRole("heading", { name: "Kanal" }))
      .toBeVisible();
  });

  it("offers no way back to a tab opened on the link, only the start page", async () => {
    const path = await open(["/c/alt"]);
    await expect
      .element(page.getByRole("button", { name: "Zurück" }))
      .not.toBeInTheDocument();
    await page.getByRole("link", { name: "Zur Startseite" }).click();
    await expect.poll(path).toBe("/");
  });

  it("speaks English too", async () => {
    setLocale("en", { persist: false });
    await open(["/chat", "/c/alt"], "Page not found");
    await expect
      .element(page.getByRole("button", { name: "Go back" }))
      .toBeVisible();
    await expect
      .element(
        page.getByText("The link may be old or mistyped.", { exact: false }),
      )
      .toBeVisible();
  });
});
