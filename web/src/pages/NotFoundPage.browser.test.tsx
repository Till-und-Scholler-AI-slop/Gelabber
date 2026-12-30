import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("./WorkspaceLayout.tsx", () => ({
  WorkspaceLayout: ({ main }: { main: ReactNode }) => (
    <div data-testid="workspace">{main}</div>
  ),
}));

import { signIn } from "../auth/session.testing.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import { NotFoundPage } from "./NotFoundPage.tsx";

/** The app at an address it does not know. */
async function open(title = "Seite nicht gefunden") {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/",
        component: () => <h1>Start</h1>,
      }),
    ]),
    defaultNotFoundComponent: NotFoundPage,
    history: createMemoryHistory({ initialEntries: ["/c/alt"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: title }))
    .toBeVisible();
  return () => router.state.location.pathname;
}

afterEach(() => {
  setLocale("de", { persist: false });
  useSession.setState({ status: "unknown", user: null });
});

describe("an address Gelabber does not know (GEL-246)", () => {
  it("leads to the start page, on the sign-in's card without an account", async () => {
    const path = await open();
    expect(page.getByTestId("workspace").query()).toBeNull();
    await page.getByRole("link", { name: "Zur Startseite" }).click();
    await expect.poll(path).toBe("/");
  });

  it("keeps the servers beside it for someone signed in", async () => {
    signIn("u1", "Mira");
    await open();
    await expect
      .element(
        page
          .getByTestId("workspace")
          .getByRole("link", { name: "Zur Startseite" }),
      )
      .toBeVisible();
  });

  it("speaks English too", async () => {
    setLocale("en", { persist: false });
    await open("Page not found");
  });
});
