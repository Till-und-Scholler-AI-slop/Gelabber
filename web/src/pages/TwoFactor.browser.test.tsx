import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-258: setting up two-factor sign-in, its recovery codes, turning it
// off, and the steps that ask for a code while it is on.

type Request = { method?: string; body?: Record<string, string> };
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

import { exportKey } from "../account/export.ts";
import { ApiError } from "../api/client.ts";
import type { SignInMethods } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import { DataSection, LeaveSection, SignInSection } from "./SecurityArea.tsx";

const USER = "00000000-0000-0000-0000-000000000001";
const CODES = Array.from({ length: 10 }, (_, i) => `abcd-efgh-ijkl-mnp${i}`);
const CODE = "123456";
const SECRET = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const GOOGLE = {
  id: "google",
  name: "Google",
  configured: true,
  connected: { email: "lena@example.test", since: "2026-11-10T10:00:00Z" },
};
const refused = (fields: Record<string, "wrong" | "required">) =>
  Promise.reject(new ApiError("validation_failed", 422, "", fields));

const NO_PASSKEYS = { available: false, registered: [] };
const OFF = { available: true, since: null, recovery_codes_left: 0 };
const ON = {
  available: true,
  since: "2026-12-01T10:00:00Z",
  recovery_codes_left: 7,
};

/** An API that knows one account, its password and the code 123456. */
let methods: SignInMethods;
const server = (path: string, { method = "GET", body }: Request = {}) => {
  const on = (left: number) => {
    methods = {
      ...methods,
      two_factor: {
        available: true,
        since: "2026-12-17T10:00:00Z",
        recovery_codes_left: left,
      },
    };
    return Promise.resolve({ recovery_codes: CODES });
  };
  const withCode = (answer: () => Promise<unknown>) =>
    methods.two_factor?.since && body?.code !== CODE
      ? refused({ code: body?.code ? "wrong" : "required" })
      : answer();
  switch (`${method} ${path}`) {
    case "GET /auth/methods":
      return Promise.resolve(methods);
    case "GET /auth/sessions":
      return Promise.resolve({ sessions: [] });
    case "POST /auth/totp/setup":
      return methods.password && body?.current_password !== "geheimgeheim"
        ? refused({ current_password: "wrong" })
        : Promise.resolve({
            secret: SECRET,
            uri: `otpauth://totp/Gelabber:lena?secret=${SECRET}`,
          });
    case "POST /auth/totp/confirm":
      return body?.code === CODE ? on(10) : refused({ code: "wrong" });
    case "POST /auth/recovery-codes":
      return withCode(() => on(10));
    case "DELETE /auth/totp":
      return withCode(() => {
        methods = { ...methods, two_factor: OFF };
        return Promise.resolve(methods);
      });
    case "POST /auth/password":
    case "DELETE /me":
      return withCode(() => Promise.resolve({ user: { id: USER } }));
    default:
      return Promise.reject(new ApiError("not_found", 404, path));
  }
};

async function security() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  client.setQueryData(exportKey(USER), { export: null, mail: true });
  await render(
    <QueryClientProvider client={client}>
      <SignInSection userId={USER} email="lena@example.test" />
      <DataSection userId={USER} />
      <LeaveSection userId={USER} />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Passwort").first()).toBeVisible();
}
const button = (name: string) => page.getByRole("button", { name });
const dialog = (name: string) => page.getByRole("dialog", { name });
const bodyOf = (path: string) =>
  api.mock.calls.findLast(([called]) => called === path)?.[1]?.body;

beforeEach(() => {
  setLocale("de", { persist: false });
  search.now = {};
  methods = {
    password: true,
    providers: [],
    two_factor: OFF,
    passkeys: NO_PASSKEYS,
  };
  api.mockReset();
  api.mockImplementation(server);
});

describe("Sicherheit → Authenticator-App", () => {
  it("is not there while the server offers no two-factor sign-in", async () => {
    methods.two_factor = { ...OFF, available: false };
    await security();
    expect(page.getByText("Authenticator-App").elements()).toHaveLength(0);
  });

  it("is set up with the password and a code, and ends on the recovery codes", async () => {
    await security();
    await userEvent.click(button("Einrichten"));
    const setUp = dialog("Authenticator-App einrichten");
    await userEvent.fill(
      setUp.getByLabelText("Aktuelles Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(setUp.getByRole("button", { name: "Weiter" }));

    await expect
      .element(
        setUp.getByRole("img", { name: "QR-Code für die Authenticator-App" }),
      )
      .toBeVisible();
    await expect
      .element(setUp.getByText("JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP"))
      .toBeVisible();
    await userEvent.fill(setUp.getByLabelText("Code aus der App"), "000000");
    await userEvent.click(setUp.getByRole("button", { name: "Einrichten" }));
    await expect
      .element(setUp.getByText("Der Code stimmt nicht."))
      .toBeVisible();
    await userEvent.fill(setUp.getByLabelText("Code aus der App"), CODE);
    await userEvent.click(setUp.getByRole("button", { name: "Einrichten" }));

    const codes = dialog("Wiederherstellungscodes");
    await expect.element(codes.getByText(CODES[0]!)).toBeVisible();
    expect(codes.getByRole("listitem").elements()).toHaveLength(10);
    await userEvent.click(codes.getByRole("button", { name: "Fertig" }));
    await expect
      .element(page.getByText(/Noch 10 Wiederherstellungscodes/))
      .toBeVisible();
  });

  it("saves the recovery codes to a file", async () => {
    methods.two_factor = ON;
    const files: Blob[] = [];
    const created = vi
      .spyOn(URL, "createObjectURL")
      .mockImplementation((file) => {
        files.push(file as Blob);
        return "blob:codes";
      });
    const clicked = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => {});
    try {
      await security();
      await expect
        .element(page.getByText(/Noch 7 Wiederherstellungscodes/))
        .toBeVisible();
      await userEvent.click(button("Neue Codes"));
      const ask = dialog("Neue Wiederherstellungscodes");
      await userEvent.fill(
        ask.getByLabelText("Code aus der Authenticator-App"),
        CODE,
      );
      await userEvent.click(
        ask.getByRole("button", { name: "Codes erstellen" }),
      );
      await userEvent.click(button("Herunterladen"));
      expect(clicked).toHaveBeenCalledOnce();
      const text = await files[0]!.text();
      for (const code of CODES) expect(text).toContain(code);
    } finally {
      created.mockRestore();
      clicked.mockRestore();
    }
  });

  it("is turned off with a code", async () => {
    methods.two_factor = ON;
    await security();
    await userEvent.click(button("Ausschalten"));
    const off = dialog("Authenticator-App ausschalten");
    await userEvent.fill(
      off.getByLabelText("Code aus der Authenticator-App"),
      CODE,
    );
    await userEvent.click(off.getByRole("button", { name: "Ausschalten" }));
    await expect.element(button("Einrichten")).toBeVisible();
  });

  it("opens again after the fresh sign-in of an account without a password", async () => {
    methods = {
      password: false,
      providers: [GOOGLE],
      two_factor: OFF,
      passkeys: NO_PASSKEYS,
    };
    search.now = { set_up_authenticator: 1 };
    await security();
    const setUp = dialog("Authenticator-App einrichten");
    await userEvent.click(setUp.getByRole("button", { name: "Weiter" }));
    await expect
      .element(setUp.getByLabelText("Code aus der App"))
      .toBeVisible();
  });
});

describe("while two-factor sign-in is on", () => {
  it("a new password needs a code", async () => {
    methods.two_factor = ON;
    await security();
    await userEvent.click(button("Ändern").last());
    const change = dialog("Passwort ändern");
    await userEvent.fill(
      change.getByLabelText("Aktuelles Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.fill(
      change.getByLabelText("Neues Passwort", { exact: true }),
      "neuesgeheimnis",
    );
    const submit = change.getByRole("button", { name: "Passwort ändern" });
    await userEvent.click(submit);
    await expect.element(change.getByText("Code: Angabe fehlt.")).toBeVisible();
    await userEvent.fill(
      change.getByLabelText("Code aus der Authenticator-App"),
      CODE,
    );
    await userEvent.click(submit);
    await expect
      .element(page.getByText("Geändert. Andere Geräte sind abgemeldet."))
      .toBeVisible();
    expect(bodyOf("/auth/password")).toEqual({
      current_password: "geheimgeheim",
      password: "neuesgeheimnis",
      code: CODE,
    });
  });

  it("deleting the account asks for a code, also when another device turned it on", async () => {
    await security();
    await expect.element(button("Einrichten")).toBeVisible();
    methods = { ...methods, two_factor: ON };
    await userEvent.click(button("Löschen"));
    const remove = dialog("Konto endgültig löschen?");
    await userEvent.fill(
      remove.getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    const submit = remove.getByRole("button", { name: "Löschen" });
    await userEvent.click(submit);
    await userEvent.fill(
      remove.getByLabelText("Code aus der Authenticator-App"),
      CODE,
    );
    await userEvent.click(submit);
    await expect
      .poll(() => bodyOf("/me"))
      // The choice for the messages goes along, kept by default (GEL-291).
      .toEqual({ password: "geheimgeheim", code: CODE, keep_messages: true });
  });
});
