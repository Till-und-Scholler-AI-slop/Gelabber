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

// GEL-262: signing in with a passkey, on /login with nothing typed, at the
// code step instead of the code, and for the desktop app on
// /passkey-sign-in.

type Request = { method?: string; body?: Record<string, unknown> };
const api = vi.hoisted(() =>
  vi.fn<(path: string, options?: Request) => Promise<unknown>>(),
);
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
const openApp = vi.hoisted(() => vi.fn<(redirect: string) => void>());
vi.mock("../auth/desktopHandoff.ts", async (original) => ({
  ...(await original<typeof import("../auth/desktopHandoff.ts")>()),
  openApp,
}));

import { ApiError } from "../api/client.ts";
import { validateDesktopSearch } from "../auth/desktopHandoff.ts";
import { setLocale } from "../i18n/locale.ts";
import { validateAuthSearch } from "../routes.tsx";
import { LoginPage } from "./LoginPage.tsx";
import { PasskeySignInPage } from "./PasskeySignInPage.tsx";
import { SignInCodePage } from "./SignInCodePage.tsx";

const TICKET = "ab".repeat(32);
const STATE = "s".repeat(43);
const CHALLENGE = "c".repeat(43);
const APP = `http://127.0.0.1:52417/callback?state=${STATE}&code=c0de`;
const testPage = window.location.href;

const bytes = (...values: number[]) => new Uint8Array(values).buffer;
const SIGNED = {
  id: "AQI",
  rawId: bytes(1, 2),
  type: "public-key",
  response: {
    authenticatorData: bytes(3),
    clientDataJSON: bytes(4),
    signature: bytes(5),
    userHandle: bytes(6),
  },
  getClientExtensionResults: () => ({}),
};
const SIGNED_JSON = {
  id: "AQI",
  rawId: "AQI",
  type: "public-key",
  response: {
    authenticatorData: "Aw",
    clientDataJSON: "BA",
    signature: "BQ",
    userHandle: "Bg",
  },
  extensions: {},
};

/** Whether `GET /auth/providers` offers passkeys. */
let offered: boolean;
/** What `login/finish` answers next. */
let finish: () => Promise<unknown>;

const server = (path: string) => {
  switch (path) {
    case "/auth/providers":
      return Promise.resolve({ providers: [], passkeys: offered });
    case "/auth/passkey/login/start":
      return Promise.resolve({
        ceremony: "ceremony-1",
        options: { publicKey: { challenge: "AQID", rpId: "localhost" } },
      });
    case "/auth/passkey/login/finish":
      return finish();
    case "/auth/login":
      return Promise.resolve({
        mfa_required: true,
        ticket: TICKET,
        passkey: true,
      });
    default:
      return Promise.reject(new ApiError("not_found", 404, path));
  }
};

async function open(address: string) {
  window.history.replaceState(null, "", address);
  const root = createRootRoute();
  const auth = createRoute({ getParentRoute: () => root, id: "auth" });
  const step = (
    path: "/login" | "/sign-in/code" | "/passkey-sign-in",
    component: () => unknown,
    validateSearch: (search: Record<string, unknown>) => object,
  ) =>
    createRoute({
      getParentRoute: () => auth,
      path,
      validateSearch,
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
        step("/login", LoginPage, validateAuthSearch),
        step("/sign-in/code", SignInCodePage, validateAuthSearch),
        step("/passkey-sign-in", PasskeySignInPage, validateDesktopSearch),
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

const button = (name: string) => page.getByRole("button", { name });
const heading = (name: string) => page.getByRole("heading", { name });
const finishBody = () =>
  api.mock.calls.findLast(
    ([path]) => path === "/auth/passkey/login/finish",
  )?.[1]?.body;
const prompt = () => vi.spyOn(navigator.credentials, "get");

beforeEach(() => {
  setLocale("de", { persist: false });
  offered = true;
  finish = () => Promise.resolve({ user: { id: "u1" }, csrf_token: "c" });
  api.mockImplementation(server);
});
afterEach(() => {
  api.mockReset();
  openApp.mockReset();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  window.history.replaceState(null, "", testPage);
});

describe("Mit Passkey anmelden on /login", () => {
  it("signs in with nothing typed and goes where the sign-in was headed", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    await open("/login?redirect=%2Finvite%2Fk7xm2pqrstuv");
    await userEvent.click(button("Mit Passkey anmelden"));
    await expect.element(heading("Einladung")).toBeVisible();
    expect(finishBody()).toEqual({
      ceremony: "ceremony-1",
      credential: SIGNED_JSON,
    });
    expect(api).toHaveBeenCalledWith(
      "/auth/passkey/login/start",
      expect.objectContaining({ body: {} }),
    );
  });

  it("says when the prompt was closed", async () => {
    prompt().mockRejectedValue(new DOMException("", "NotAllowedError"));
    await open("/login");
    await userEvent.click(button("Mit Passkey anmelden"));
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Die Anmeldung mit dem Passkey wurde abgebrochen.");
  });

  it("says when no account here has the passkey", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    finish = () => Promise.reject(new ApiError("passkey_rejected", 401, ""));
    await open("/login");
    await userEvent.click(button("Mit Passkey anmelden"));
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Dieser Passkey gehört zu keinem Konto hier oder wurde entfernt.",
      );
  });

  // GEL-287: a deactivated account comes back only when its owner asks.
  it("asks before restoring a deactivated account, then asks for the passkey again", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    finish = () =>
      Promise.reject(new ApiError("account_deactivated", 403, "deactivated"));
    await open("/login");
    await userEvent.click(button("Mit Passkey anmelden"));
    const dialog = page.getByRole("dialog", {
      name: "Dein Konto ist deaktiviert",
    });
    await expect.element(dialog).toBeVisible();
    expect(finishBody()).not.toHaveProperty("restore");

    finish = () => Promise.resolve({ user: { id: "u1" }, csrf_token: "c" });
    await userEvent.click(
      dialog.getByRole("button", { name: "Konto wiederherstellen" }),
    );
    await expect.poll(() => finishBody()?.restore).toBe(true);
    expect(navigator.credentials.get).toHaveBeenCalledTimes(2);
  });

  // GEL-291: a deleted account waiting for its purge names the date.
  it("names the date of a pending deletion before restoring it", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    finish = () =>
      Promise.reject(
        new ApiError(
          "account_deactivated",
          403,
          "This account is scheduled for deletion.",
          {},
          null,
          { error: "account_deactivated", until: "2027-01-01T12:00:00Z" },
        ),
      );
    await open("/login");
    await userEvent.click(button("Mit Passkey anmelden"));
    const dialog = page.getByRole("dialog", {
      name: "Dein Konto wird gelöscht",
    });
    await expect
      .element(
        dialog.getByText(
          "Am 1. Januar 2027 wird es endgültig gelöscht. Stellst du es jetzt wieder her, ist alles wie vorher.",
        ),
      )
      .toBeVisible();

    finish = () => Promise.resolve({ user: { id: "u1" }, csrf_token: "c" });
    await userEvent.click(
      dialog.getByRole("button", { name: "Konto wiederherstellen" }),
    );
    await expect.poll(() => finishBody()?.restore).toBe(true);
  });

  it("is not offered while the server has no passkeys", async () => {
    offered = false;
    await open("/login");
    await expect.element(heading("Anmelden")).toBeVisible();
    await expect.poll(() => api.mock.calls.length).toBeGreaterThan(0);
    expect(button("Mit Passkey anmelden").elements()).toHaveLength(0);
  });

  it("is not offered in a browser without passkeys", async () => {
    vi.stubGlobal("PublicKeyCredential", undefined);
    await open("/login");
    await expect.element(heading("Anmelden")).toBeVisible();
    await expect.poll(() => api.mock.calls.length).toBeGreaterThan(0);
    expect(button("Mit Passkey anmelden").elements()).toHaveLength(0);
  });
});

describe("Stattdessen Passkey verwenden at the code step", () => {
  it("follows the password, signs in with the ticket and goes on", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    await open("/login?redirect=%2Finvite%2Fk7xm2pqrstuv");
    await userEvent.fill(
      page.getByLabelText("E-Mail-Adresse"),
      "lena@example.org",
    );
    await userEvent.fill(
      page.getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(button("Anmelden"));
    await expect.element(heading("Code eingeben")).toBeVisible();
    await expect.poll(() => window.location.hash).toBe("");

    await userEvent.click(button("Stattdessen Passkey verwenden"));
    await expect.element(heading("Einladung")).toBeVisible();
    expect(api).toHaveBeenCalledWith(
      "/auth/passkey/login/start",
      expect.objectContaining({ body: { ticket: TICKET } }),
    );
    expect(finishBody()).toEqual({
      ceremony: "ceremony-1",
      credential: SIGNED_JSON,
      ticket: TICKET,
    });
  });

  it("is not offered for an account without a passkey", async () => {
    await open(`/sign-in/code#ticket=${TICKET}`);
    await expect.element(heading("Code eingeben")).toBeVisible();
    expect(button("Stattdessen Passkey verwenden").elements()).toHaveLength(0);
  });

  it("starts over once the ticket has expired", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    finish = () => Promise.reject(new ApiError("token_invalid", 410, ""));
    await open(`/sign-in/code#ticket=${TICKET}&passkey=1`);
    await userEvent.click(button("Stattdessen Passkey verwenden"));
    await expect.element(heading("Anmeldung abgelaufen")).toBeVisible();
  });
});

describe("/passkey-sign-in for the desktop app", () => {
  const address = `/passkey-sign-in?port=52417&state=${STATE}&challenge=${CHALLENGE}`;

  it("signs in for the app and goes on to it", async () => {
    prompt().mockResolvedValue(SIGNED as unknown as Credential);
    finish = () => Promise.resolve({ redirect: APP });
    await open(address);
    await userEvent.click(button("Mit Passkey anmelden"));
    await expect.poll(() => openApp.mock.calls).toEqual([[APP]]);
    expect(finishBody()).toEqual({
      ceremony: "ceremony-1",
      credential: SIGNED_JSON,
      desktop: { port: 52417, state: STATE, challenge: CHALLENGE },
    });
  });

  it("shows the error and tries again", async () => {
    const get = prompt().mockRejectedValue(
      new DOMException("", "NotAllowedError"),
    );
    finish = () => Promise.resolve({ redirect: APP });
    await open(address);
    await userEvent.click(button("Mit Passkey anmelden"));
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Die Anmeldung mit dem Passkey wurde abgebrochen.");

    get.mockResolvedValue(SIGNED as unknown as Credential);
    await userEvent.click(button("Erneut versuchen"));
    await expect.poll(() => openApp.mock.calls).toEqual([[APP]]);
  });

  it("says when the app's address is incomplete", async () => {
    await open(`/passkey-sign-in?port=52417&state=${STATE}`);
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Dieser Link ist unvollständig. Starte die Anmeldung in der App noch einmal.",
      );
    expect(button("Mit Passkey anmelden").elements()).toHaveLength(0);
  });
});
