import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-262: Sicherheit → Anmeldung → Passkeys lists the account's passkeys,
// adds one through the browser's prompt and removes one, and never the
// account's last way to sign in.

type Request = { method?: string; body?: Record<string, unknown> };
const api = vi.hoisted(() =>
  vi.fn<(path: string, options?: Request) => Promise<unknown>>(),
);
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
vi.mock("../pwa/push.ts", () => ({ syncPush: () => Promise.resolve("off") }));
const search = vi.hoisted(() => ({ now: {} as Record<string, unknown> }));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  ...(await import("../components/settingsLink.testing.tsx")),
  useSearch: () => search.now,
  useNavigate: () => () => Promise.resolve(),
}));

import { ApiError } from "../api/client.ts";
import type { Passkey, SignInMethods } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import { SignInSection } from "./SecurityArea.tsx";

const USER = "00000000-0000-0000-0000-000000000001";
const PASSWORD = "geheimgeheim";
const MACBOOK: Passkey = {
  id: "11111111-1111-1111-1111-111111111111",
  name: "MacBook",
  created_at: "2026-12-01T10:00:00Z",
  last_used_at: "2026-12-17T10:00:00Z",
};
const YUBIKEY: Passkey = {
  id: "22222222-2222-2222-2222-222222222222",
  name: "YubiKey",
  created_at: "2026-12-02T10:00:00Z",
  last_used_at: null,
};
const refused = (fields: Record<string, string>) =>
  Promise.reject(new ApiError("validation_failed", 422, "", fields as never));

const bytes = (...values: number[]) => new Uint8Array(values).buffer;
const NEW_CREDENTIAL = {
  id: "AQI",
  rawId: bytes(1, 2),
  type: "public-key",
  response: {
    attestationObject: bytes(3),
    clientDataJSON: bytes(4),
    getTransports: () => ["usb"],
  },
  getClientExtensionResults: () => ({}),
};

/** An API that knows one account, its password and its passkeys. */
let methods: SignInMethods;
const withPasskeys = (registered: Passkey[]): SignInMethods => ({
  ...methods,
  passkeys: { available: true, registered },
});
const server = (path: string, { method = "GET", body }: Request = {}) => {
  const confirmed = () =>
    !methods.password || body?.current_password === PASSWORD;
  switch (`${method} ${path}`) {
    case "GET /auth/methods":
      return Promise.resolve(methods);
    case "GET /auth/sessions":
      return Promise.resolve({ sessions: [] });
    case "POST /auth/passkeys/register/start":
      return confirmed()
        ? Promise.resolve({
            ceremony: "ceremony-1",
            options: {
              publicKey: {
                rp: { id: "localhost", name: "Gelabber" },
                user: { id: "AQ", name: "lena", displayName: "Lena" },
                challenge: "AQID",
                pubKeyCredParams: [{ type: "public-key", alg: -7 }],
              },
            },
          })
        : refused({ current_password: "wrong" });
    case "POST /auth/passkeys/register/finish":
      if (body?.name === "x".repeat(64) + "!")
        return refused({ name: "too_long" });
      methods = withPasskeys([
        ...methods.passkeys.registered,
        {
          id: "33333333-3333-3333-3333-333333333333",
          name: String(body?.name),
          created_at: "2026-12-18T10:00:00Z",
          last_used_at: null,
        },
      ]);
      return Promise.resolve(methods);
    case `DELETE /auth/passkeys/${YUBIKEY.id}`:
      if (!confirmed()) return refused({ current_password: "wrong" });
      methods = withPasskeys([MACBOOK]);
      return Promise.resolve(methods);
    default:
      return Promise.reject(new ApiError("not_found", 404, path));
  }
};

async function security() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  await render(
    <QueryClientProvider client={client}>
      <SignInSection userId={USER} email="lena@example.test" />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Passwort").first()).toBeVisible();
}
const button = (name: string) => page.getByRole("button", { name });
const dialog = (name: string) => page.getByRole("dialog", { name });
const bodyOf = (path: string) =>
  api.mock.calls.findLast(([called]) => called === path)?.[1]?.body;
const create = () => vi.spyOn(navigator.credentials, "create");

beforeEach(() => {
  setLocale("de", { persist: false });
  search.now = {};
  methods = {
    password: true,
    providers: [],
    two_factor: { available: false, since: null, recovery_codes_left: 0 },
    passkeys: { available: false, registered: [] },
  };
  methods = withPasskeys([MACBOOK, YUBIKEY]);
  api.mockReset();
  api.mockImplementation(server);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("Sicherheit → Passkeys", () => {
  it("lists each passkey with when it was added and last used", async () => {
    await security();
    await expect.element(page.getByText("MacBook")).toBeVisible();
    await expect
      .element(
        page.getByText(
          "Hinzugefügt am 1. Dezember 2026. Zuletzt verwendet am 17. Dezember 2026.",
        ),
      )
      .toBeVisible();
    await expect
      .element(
        page.getByText(
          "Hinzugefügt am 2. Dezember 2026. Noch nicht verwendet.",
        ),
      )
      .toBeVisible();
  });

  it("is not there while the server offers no passkeys", async () => {
    methods = { ...methods, passkeys: { available: false, registered: [] } };
    await security();
    expect(page.getByText("Passkeys").elements()).toHaveLength(0);
  });

  it("offers no adding in a browser without passkeys", async () => {
    vi.stubGlobal("PublicKeyCredential", undefined);
    await security();
    await expect.element(page.getByText("MacBook")).toBeVisible();
    expect(button("Passkey hinzufügen").elements()).toHaveLength(0);
  });

  it("adds one with a name and the password, through the browser's prompt", async () => {
    const prompt = create().mockResolvedValue(
      NEW_CREDENTIAL as unknown as Credential,
    );
    await security();
    await userEvent.click(button("Passkey hinzufügen"));
    const add = dialog("Passkey hinzufügen");
    await userEvent.fill(add.getByLabelText("Name"), "  Pixel  ");
    await userEvent.fill(
      add.getByLabelText("Aktuelles Passwort", { exact: true }),
      "falsch",
    );
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect
      .element(add.getByText("Das Passwort stimmt nicht."))
      .toBeVisible();
    expect(prompt).not.toHaveBeenCalled();

    await userEvent.fill(
      add.getByLabelText("Aktuelles Passwort", { exact: true }),
      PASSWORD,
    );
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect.element(page.getByText("Pixel")).toBeVisible();
    await expect.element(page.getByText("Hinzugefügt.")).toBeVisible();
    expect(bodyOf("/auth/passkeys/register/finish")).toEqual({
      ceremony: "ceremony-1",
      name: "Pixel",
      credential: {
        id: "AQI",
        rawId: "AQI",
        type: "public-key",
        response: {
          attestationObject: "Aw",
          clientDataJSON: "BA",
          transports: ["usb"],
        },
        extensions: {},
      },
    });
  });

  it("sends a name the server refused again without a second prompt", async () => {
    const prompt = create().mockResolvedValue(
      NEW_CREDENTIAL as unknown as Credential,
    );
    methods = { ...methods, password: false };
    methods = withPasskeys([MACBOOK]);
    await security();
    await userEvent.click(button("Passkey hinzufügen"));
    const add = dialog("Passkey hinzufügen");
    await userEvent.fill(add.getByLabelText("Name"), "x".repeat(65));
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect.element(add.getByText("Name: zu lang.")).toBeVisible();
    expect(prompt).not.toHaveBeenCalled();

    // The server counts what this page did not.
    api.mockImplementation((path, options) =>
      path === "/auth/passkeys/register/finish" &&
      options?.body?.name === "Pixel"
        ? refused({ name: "too_long" })
        : server(path, options),
    );
    await userEvent.fill(add.getByLabelText("Name"), "Pixel");
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect.element(add.getByText("Name: zu lang.")).toBeVisible();
    await userEvent.fill(add.getByLabelText("Name"), "Pixel 9");
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect.element(page.getByText("Pixel 9")).toBeVisible();
    expect(prompt).toHaveBeenCalledTimes(1);
    expect(bodyOf("/auth/passkeys/register/finish")).toMatchObject({
      ceremony: "ceremony-1",
      name: "Pixel 9",
    });
  });

  it("says so when the prompt was closed, and keeps the dialog", async () => {
    create().mockRejectedValue(new DOMException("closed", "NotAllowedError"));
    methods = { ...methods, password: false };
    methods = withPasskeys([MACBOOK]);
    await security();
    await userEvent.click(button("Passkey hinzufügen"));
    const add = dialog("Passkey hinzufügen");
    await userEvent.fill(add.getByLabelText("Name"), "Pixel");
    await userEvent.click(
      add.getByRole("button", { name: "Passkey hinzufügen" }),
    );
    await expect
      .element(add.getByRole("alert"))
      .toHaveTextContent("Das Hinzufügen wurde abgebrochen.");
  });

  it("opens Passkey hinzufügen from the address the desktop app opens", async () => {
    search.now = { add_passkey: 1 };
    await security();
    await expect.element(dialog("Passkey hinzufügen")).toBeVisible();
  });

  it("removes one after the question and the password", async () => {
    await security();
    await userEvent.click(
      page
        .getByRole("listitem")
        .filter({ hasText: "YubiKey" })
        .getByRole("button", { name: "Entfernen" }),
    );
    const remove = page.getByRole("alertdialog", {
      name: "Passkey „YubiKey“ entfernen?",
    });
    await expect
      .element(
        remove.getByText(
          "Mit diesem Passkey kannst du dich danach nicht mehr anmelden.",
        ),
      )
      .toBeVisible();
    await userEvent.fill(
      remove.getByLabelText("Aktuelles Passwort", { exact: true }),
      PASSWORD,
    );
    await userEvent.click(remove.getByRole("button", { name: "Entfernen" }));
    await expect.element(page.getByText("Entfernt.")).toBeVisible();
    expect(page.getByText("YubiKey").elements()).toHaveLength(0);
    expect(bodyOf(`/auth/passkeys/${YUBIKEY.id}`)).toEqual({
      current_password: PASSWORD,
    });
  });

  it("asks for the authenticator code instead while two-factor sign-in is on", async () => {
    methods = {
      ...methods,
      two_factor: {
        available: true,
        since: "2026-12-01T10:00:00Z",
        recovery_codes_left: 10,
      },
    };
    await security();
    await userEvent.click(
      page
        .getByRole("listitem")
        .filter({ hasText: "YubiKey" })
        .getByRole("button", { name: "Entfernen" }),
    );
    const remove = page.getByRole("alertdialog");
    await expect
      .element(remove.getByLabelText("Aktuelles Passwort", { exact: true }))
      .not.toBeInTheDocument();
    await userEvent.fill(
      remove.getByLabelText("Code aus der Authenticator-App"),
      "123456",
    );
    api.mockImplementation((path, options) =>
      path === `/auth/passkeys/${YUBIKEY.id}`
        ? Promise.resolve(withPasskeys([MACBOOK]))
        : server(path, options),
    );
    await userEvent.click(remove.getByRole("button", { name: "Entfernen" }));
    await expect.element(page.getByText("Entfernt.")).toBeVisible();
    expect(bodyOf(`/auth/passkeys/${YUBIKEY.id}`)).toEqual({ code: "123456" });
  });

  it("keeps the last passkey of an account without password or provider, and says why", async () => {
    methods = { ...methods, password: false };
    methods = withPasskeys([MACBOOK]);
    await security();
    const remove = page
      .getByRole("listitem")
      .filter({ hasText: "MacBook" })
      .getByRole("button", { name: "Entfernen" });
    await expect.element(remove).toHaveAttribute("aria-disabled", "true");
    await userEvent.hover(remove);
    await expect
      .element(
        page.getByText(
          "Das ist deine letzte Möglichkeit, dich anzumelden. Lege zuerst ein Passwort fest oder füge einen weiteren Passkey hinzu.",
        ),
      )
      .toBeVisible();
    // Playwright waits for an aria-disabled button to be enabled.
    await userEvent.click(remove, { force: true });
    expect(page.getByRole("alertdialog").elements()).toHaveLength(0);
  });

  it("lets a provider go while a passkey remains", async () => {
    methods = {
      ...withPasskeys([MACBOOK]),
      password: false,
      providers: [
        {
          id: "google",
          name: "Google",
          configured: true,
          connected: {
            email: "lena@example.test",
            since: "2026-11-10T10:00:00Z",
          },
        },
      ],
    };
    await security();
    await expect
      .element(button("Trennen"))
      .not.toHaveAttribute("aria-disabled");
    // With the provider the passkey is not the last way in.
    await expect
      .element(
        page
          .getByRole("listitem")
          .filter({ hasText: "MacBook" })
          .getByRole("button", { name: "Entfernen" }),
      )
      .not.toHaveAttribute("aria-disabled");
  });
});
