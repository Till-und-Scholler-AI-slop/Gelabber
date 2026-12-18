import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
vi.mock("../auth/mail.ts", async (original) => ({
  ...(await original<typeof import("../auth/mail.ts")>()),
  useLinkToken: () => "f".repeat(64),
}));

import { ApiError } from "../api/client.ts";
import { SECURITY_PATH } from "../auth/signInMethods.ts";
import type { User } from "../auth/types.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { Toasts } from "../components/Toasts.tsx";
import { setLocale } from "../i18n/locale.ts";
import { ResetPasswordPage } from "./ResetPasswordPage.tsx";

const lena: User = {
  id: "u1",
  email: "lena@example.com",
  name: "Lena",
  username: "lena",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};

/** The reset page from a mailed link, the start page it goes on to and
 * Sicherheit, with the window's toasts. */
async function resetWith(
  providersRemoved: number,
  answer: object = { user: lena, csrf_token: "c" },
) {
  api.mockResolvedValue({ ...answer, providers_removed: providersRemoved });
  await showResetPage();
  await page.getByLabelText("Neues Passwort").fill("password123");
  await page.getByRole("button", { name: "Passwort speichern" }).click();
  await expect
    .element(page.getByRole("heading", { name: "Start" }))
    .toBeVisible();
}

async function showResetPage() {
  const root = createRootRoute({
    component: () => (
      <>
        <Outlet />
        <Toasts />
      </>
    ),
  });
  const routes = [
    createRoute({
      getParentRoute: () => root,
      path: "/reset-password",
      component: ResetPasswordPage,
    }),
    createRoute({
      getParentRoute: () => root,
      path: "/",
      component: () => <h1>Start</h1>,
    }),
    createRoute({
      getParentRoute: () => root,
      path: "/sign-in/code",
      component: () => <h1>Start</h1>,
    }),
    createRoute({
      getParentRoute: () => root,
      path: SECURITY_PATH,
      component: () => <h1>Sicherheit</h1>,
    }),
  ];
  const router = createRouter({
    routeTree: root.addChildren(routes),
    history: createMemoryHistory({ initialEntries: ["/reset-password"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByText(/Eine Anmeldung über einen Anbieter wie Google/))
    .toBeVisible();
}

beforeEach(() => setLocale("de", { persist: false }));
afterEach(() => {
  api.mockReset();
  clearToasts();
});

describe("a password reset (GEL-243)", () => {
  it("says a removed provider sign-in can be connected again in Sicherheit", async () => {
    await resetWith(1);

    await expect
      .element(
        page.getByText(/Die Anmeldung über einen Anbieter wurde entfernt/),
      )
      .toBeVisible();
    await page.getByRole("button", { name: "Sicherheit öffnen" }).click();

    await expect
      .element(page.getByRole("heading", { name: "Sicherheit" }))
      .toBeVisible();
  });

  it("offers no way to Sicherheit while a code is still asked (GEL-258)", async () => {
    await resetWith(1, { mfa_required: true, ticket: "ab".repeat(32) });

    await expect
      .element(
        page.getByText(/Die Anmeldung über einen Anbieter wurde entfernt/),
      )
      .toBeVisible();
    expect(useToasts.getState().toasts[0]?.action).toBeUndefined();
  });

  it("says only that the password changed when no sign-in was removed", async () => {
    await resetWith(0);

    await expect
      .element(
        page.getByText("Passwort geändert. Andere Geräte sind abgemeldet."),
      )
      .toBeVisible();
    expect(useToasts.getState().toasts).toEqual([
      expect.objectContaining({
        message: "Passwort geändert. Andere Geräte sind abgemeldet.",
      }),
    ]);
    expect(useToasts.getState().toasts[0]?.action).toBeUndefined();
  });
});

describe("a password reset of a deactivated account (GEL-287)", () => {
  const deactivated = () =>
    new ApiError("account_deactivated", 403, "This account is deactivated.");
  const bodies = () =>
    api.mock.calls.map(([, options]) => (options as { body: object }).body);

  async function refused() {
    api.mockRejectedValueOnce(deactivated());
    await showResetPage();
    await page.getByLabelText("Neues Passwort").fill("password123");
    await page.getByRole("button", { name: "Passwort speichern" }).click();
    const dialog = page.getByRole("dialog", {
      name: "Dein Konto ist deaktiviert",
    });
    await expect.element(dialog).toBeVisible();
    return dialog;
  }

  it("sends the same reset again with restore", async () => {
    const dialog = await refused();
    api.mockResolvedValue({
      user: lena,
      csrf_token: "c",
      providers_removed: 0,
    });
    await dialog
      .getByRole("button", { name: "Konto wiederherstellen" })
      .click();

    await expect
      .element(page.getByRole("heading", { name: "Start" }))
      .toBeVisible();
    const [first, second] = bodies();
    expect(first).not.toHaveProperty("restore");
    expect(second).toEqual({ ...first, restore: true });
    expect(second).toMatchObject({ password: "password123" });
  });

  it("sends nothing on Abbrechen and keeps the form", async () => {
    const dialog = await refused();
    await dialog.getByRole("button", { name: "Abbrechen" }).click();

    await expect.element(dialog).not.toBeInTheDocument();
    await expect
      .element(page.getByLabelText("Neues Passwort"))
      .toHaveValue("password123");
    expect(api).toHaveBeenCalledTimes(1);
  });
});
