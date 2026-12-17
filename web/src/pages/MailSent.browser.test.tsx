import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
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

import { ApiError } from "../api/client.ts";
import type { User } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import { CONFIRMATION_CHECK_MS, MailSent } from "./RegisterPage.tsx";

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
const CHECK = {
  email: "lena@example.com",
  password: "password123",
  resend_confirmation: false,
  mfa: true,
};
const unverified = () =>
  new ApiError("email_unverified", 403, "Confirm your address first.");

/** The card at /register, as RegisterPage shows it after "Registrieren",
 * with the invite it continues to. */
async function mount() {
  const root = createRootRoute();
  const card = createRoute({
    getParentRoute: () => root,
    path: "/register",
    component: () => (
      <MailSent
        email="lena@example.com"
        password="password123"
        redirect="/invite/k7xm2pqrstuv"
        onOtherAddress={() => {}}
      />
    ),
  });
  const invite = createRoute({
    getParentRoute: () => root,
    path: "/invite/$code",
    component: () => <h1>Einladung</h1>,
  });
  const router = createRouter({
    routeTree: root.addChildren([card, invite]),
    history: createMemoryHistory({ initialEntries: ["/register"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: "Postfach prüfen" }))
    .toBeVisible();
}

const confirmed = () =>
  page.getByRole("button", { name: "Ich habe bestätigt" });
const loginCalls = () =>
  api.mock.calls.filter(([path]) => path === "/auth/login");
const focusWindow = () => window.dispatchEvent(new Event("focus"));

let now = 1_000_000;
beforeEach(() => {
  setLocale("de", { persist: false });
  now = 1_000_000;
  vi.spyOn(Date, "now").mockImplementation(() => now);
});
afterEach(() => {
  api.mockReset();
  vi.restoreAllMocks();
});

describe("the check-inbox card (GEL-243)", () => {
  it("signs in once the address is confirmed, when the tab is back", async () => {
    api.mockResolvedValue({ user: lena, csrf_token: "c" });
    await mount();

    document.dispatchEvent(new Event("visibilitychange"));

    await expect
      .element(page.getByRole("heading", { name: "Einladung" }))
      .toBeVisible();
    expect(loginCalls()).toEqual([
      ["/auth/login", expect.objectContaining({ body: CHECK })],
    ]);
  });

  it("checks on focus at most once in ten seconds, without a word or a mail", async () => {
    api.mockRejectedValue(unverified());
    await mount();

    focusWindow();
    await expect.poll(() => loginCalls().length).toBe(1);
    await expect.element(confirmed()).toBeEnabled();
    focusWindow();
    now += CONFIRMATION_CHECK_MS;
    focusWindow();
    await expect.poll(() => loginCalls().length).toBe(2);
    await expect.element(confirmed()).toBeEnabled();

    expect(
      loginCalls().every(([, init]) => init.body.resend_confirmation === false),
    ).toBe(true);
    // Nothing was sent, and nobody asked.
    expect(page.getByRole("status").element().textContent).toBe("");
  });

  it("checks on the button and says when the address is not confirmed yet", async () => {
    api.mockRejectedValueOnce(unverified());
    await mount();

    await confirmed().click();

    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Noch nicht bestätigt. Öffne den Link aus der Mail.");
    expect(loginCalls()).toEqual([
      ["/auth/login", expect.objectContaining({ body: CHECK })],
    ]);

    // Pressed again within the ten seconds, once the link was opened.
    api.mockResolvedValueOnce({ user: lena, csrf_token: "c" });
    await confirmed().click();
    await expect
      .element(page.getByRole("heading", { name: "Einladung" }))
      .toBeVisible();
    expect(loginCalls()).toHaveLength(2);
  });

  it("starts no check while one is on its way", async () => {
    let answer: (error: ApiError) => void = () => {};
    api.mockImplementationOnce(
      () => new Promise((_, reject) => (answer = reject)),
    );
    api.mockRejectedValue(unverified());
    await mount();

    await confirmed().click();
    await expect
      .element(page.getByRole("button", { name: "Anmelden…" }))
      .toBeDisabled();
    now += CONFIRMATION_CHECK_MS;
    focusWindow();
    answer(unverified());
    await expect.element(confirmed()).toBeEnabled();
    expect(loginCalls()).toHaveLength(1);

    // The press was ten seconds ago: the next return checks again.
    focusWindow();
    await expect.poll(() => loginCalls().length).toBe(2);
  });

  it("speaks English too", async () => {
    setLocale("en", { persist: false });
    api.mockRejectedValueOnce(unverified());
    const root = createRootRoute({
      component: () => (
        <MailSent
          email="lena@example.com"
          password="password123"
          redirect={undefined}
          onOtherAddress={() => {}}
        />
      ),
    });
    const router = createRouter({
      routeTree: root,
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    await render(
      <QueryClientProvider client={new QueryClient()}>
        <RouterProvider router={router as never} />
      </QueryClientProvider>,
    );

    await page.getByRole("button", { name: "I’ve confirmed it" }).click();

    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Not confirmed yet. Open the link in the email.");
  });
});
