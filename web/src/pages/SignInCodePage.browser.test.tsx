import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createBrowserHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-258: an account with two-factor sign-in asks for a code after the
// password, and goes on to where the sign-in was headed.

const api = vi.hoisted(() => vi.fn<(path: string) => Promise<unknown>>());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));

import { ApiError } from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import { validateAuthSearch } from "../routes.tsx";
import { LoginPage } from "./LoginPage.tsx";
import { SignInCodePage } from "./SignInCodePage.tsx";

const TICKET = "ab".repeat(32);
const testPage = window.location.href;

/** What `/auth/login/mfa` answers next. */
let codeAnswer: () => Promise<unknown>;

async function open(address: string) {
  window.history.replaceState(null, "", address);
  const root = createRootRoute();
  const auth = createRoute({ getParentRoute: () => root, id: "auth" });
  const step = (path: "/login" | "/sign-in/code", component: () => unknown) =>
    createRoute({
      getParentRoute: () => auth,
      path,
      validateSearch: validateAuthSearch,
      component: component as never,
    });
  const invite = createRoute({
    getParentRoute: () => root,
    path: "/invite/$code",
    component: () => <h1>Einladung</h1>,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      auth.addChildren([
        step("/login", LoginPage),
        step("/sign-in/code", SignInCodePage),
      ]),
      invite,
    ]),
    history: createBrowserHistory(),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

const heading = (name: string) => page.getByRole("heading", { name });
async function enter(code: string) {
  await userEvent.fill(page.getByLabelText("Code"), code);
  await userEvent.click(page.getByRole("button", { name: "Anmelden" }));
}

beforeEach(() => {
  setLocale("de", { persist: false });
  api.mockImplementation((path) => {
    if (path === "/auth/login")
      return Promise.resolve({ mfa_required: true, ticket: TICKET });
    if (path === "/auth/login/mfa") return codeAnswer();
    return Promise.reject(new ApiError("not_found", 404, path));
  });
});
afterEach(() => {
  api.mockReset();
  window.history.replaceState(null, "", testPage);
});

describe("the code step of two-factor sign-in", () => {
  it("follows the password, then goes on to the invite", async () => {
    await open("/login?redirect=%2Finvite%2Fk7xm2pqrstuv");
    await userEvent.fill(
      page.getByLabelText("E-Mail-Adresse"),
      "lena@example.org",
    );
    await userEvent.fill(
      page.getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(page.getByRole("button", { name: "Anmelden" }));
    await expect.element(heading("Code eingeben")).toBeVisible();
    // The history must not keep the ticket.
    await expect.poll(() => window.location.hash).toBe("");

    codeAnswer = () =>
      Promise.reject(
        new ApiError("validation_failed", 422, "", { code: "wrong" }),
      );
    await enter("000000");
    await expect
      .element(page.getByText("Der Code stimmt nicht."))
      .toBeVisible();

    codeAnswer = () => Promise.resolve({ user: { id: "u1" }, csrf_token: "c" });
    await enter(" 123456 ");
    await expect.element(heading("Einladung")).toBeVisible();
    expect(api).toHaveBeenLastCalledWith(
      "/auth/login/mfa",
      expect.objectContaining({ body: { ticket: TICKET, code: "123456" } }),
    );
  });

  it("says how long five wrong codes block it", async () => {
    codeAnswer = () =>
      Promise.reject(new ApiError("rate_limited", 429, "", {}, 900));
    await open(`/sign-in/code#ticket=${TICKET}`);
    await enter("123456");
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Zu viele Versuche. Bitte 15 Minuten warten.");
  });

  it("starts over once the ticket has expired, and keeps the target", async () => {
    codeAnswer = () => Promise.reject(new ApiError("token_invalid", 410, ""));
    await open(
      `/sign-in/code?redirect=%2Finvite%2Fk7xm2pqrstuv#ticket=${TICKET}`,
    );
    await enter("123456");
    await expect.element(heading("Anmeldung abgelaufen")).toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Zur Anmeldung" }))
      .toHaveAttribute("href", "/login?redirect=%2Finvite%2Fk7xm2pqrstuv");
  });
});
