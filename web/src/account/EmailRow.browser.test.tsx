import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-273: Sicherheit shows the address masked until "Anzeigen", and
// "E-Mail ändern" moves the account to a new one.

type Request = { method?: string; body?: Record<string, unknown> };
const api = vi.hoisted(() =>
  vi.fn<(path: string, options?: Request) => Promise<unknown>>(),
);
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useSearch: () => ({}),
  useNavigate: () => () => Promise.resolve(),
}));

import { ApiError } from "../api/client.ts";
import { resetSessionForTests } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import { SecurityArea } from "../pages/SecurityArea.tsx";

const lena: User = {
  id: "00000000-0000-0000-0000-000000000001",
  email: "lena@example.test",
  name: "Lena",
  username: "lena",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};
const NEW = "neu@example.test";

/** What `POST /auth/email` answers, given the request body. */
let answer: (body: Record<string, unknown>) => Promise<unknown>;
let mail: boolean;

const server = (path: string, { method = "GET", body }: Request = {}) => {
  switch (`${method} ${path}`) {
    case "GET /auth/mail":
      return Promise.resolve({ enabled: mail });
    case "GET /auth/methods":
      return Promise.resolve({
        password: true,
        providers: [],
        two_factor: { available: false, since: null, recovery_codes_left: 0 },
        passkeys: { available: false, registered: [] },
      });
    case "POST /auth/email":
      return answer(body ?? {});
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
      <SecurityArea />
    </QueryClientProvider>,
  );
}

const button = (name: string) => page.getByRole("button", { name });
const dialog = () =>
  page.getByRole("dialog", { name: "E-Mail-Adresse ändern" });
const line = (address: string) =>
  page.getByText(`Angemeldet als ${address}`, { exact: true });
const posts = () =>
  api.mock.calls
    .filter(([path, options]) => path === "/auth/email" && options?.body)
    .map(([, options]) => options?.body);

/** Opens the dialog and fills the address and the password. */
async function fill(address = NEW) {
  await userEvent.click(button("E-Mail ändern"));
  await userEvent.fill(dialog().getByLabelText("Neue E-Mail-Adresse"), address);
  await userEvent.fill(
    dialog().getByLabelText("Aktuelles Passwort"),
    "geheimgeheim",
  );
}

beforeEach(() => {
  setLocale("de", { persist: false });
  useSession.setState({ status: "authenticated", user: lena });
  mail = true;
  answer = () => Promise.resolve({ confirmation_sent: true });
  api.mockReset();
  api.mockImplementation(server);
});
afterEach(() => resetSessionForTests());

describe("the address in Sicherheit", () => {
  it("is masked until Anzeigen, and Verbergen masks it again", async () => {
    await security();
    await expect.element(line("l•••@example.test")).toBeVisible();
    const show = button("Anzeigen");
    await expect.element(show).toHaveAttribute("aria-pressed", "false");

    await userEvent.click(show);
    await expect.element(line("lena@example.test")).toBeVisible();
    const hide = button("Verbergen");
    await expect.element(hide).toHaveAttribute("aria-pressed", "true");

    await userEvent.click(hide);
    await expect.element(line("l•••@example.test")).toBeVisible();
  });
});

describe("E-Mail ändern", () => {
  it("with account mail sends a link to the new address and changes nothing yet", async () => {
    await security();
    await fill();
    await userEvent.click(
      dialog().getByRole("button", { name: "Link senden" }),
    );
    await expect
      .element(
        dialog().getByText(
          `Wir haben einen Link an ${NEW} geschickt. Er gilt 24 Stunden. Bis du ihn öffnest, bleibt deine bisherige Adresse.`,
        ),
      )
      .toBeVisible();
    expect(posts()).toEqual([
      { email: NEW, current_password: "geheimgeheim", code: undefined },
    ]);
    expect(useSession.getState().user?.email).toBe(lena.email);
  });

  it("without account mail shows the new address in full before it changes it", async () => {
    mail = false;
    answer = () => Promise.resolve({ user: { ...lena, email: NEW } });
    await security();
    await fill();
    await userEvent.click(dialog().getByRole("button", { name: "Weiter" }));
    await expect
      .element(dialog().getByText(NEW, { exact: true }))
      .toBeVisible();
    expect(posts()).toEqual([]);

    await userEvent.click(
      dialog().getByRole("button", { name: "Adresse ändern" }),
    );
    await expect
      .element(dialog().getByText(`Deine E-Mail-Adresse ist jetzt ${NEW}.`))
      .toBeVisible();
    expect(posts()).toEqual([
      { email: NEW, current_password: "geheimgeheim", code: undefined },
    ]);
    // The button under the message, not the dialog's ×.
    await userEvent.click(dialog().getByText("Schließen", { exact: true }));
    await expect.element(line("n•••@example.test")).toBeVisible();
  });

  it("asks for the code once the server wants one", async () => {
    answer = (body) =>
      body.code === "123456"
        ? Promise.resolve({ confirmation_sent: true })
        : Promise.reject(
            new ApiError("validation_failed", 422, "", { code: "required" }),
          );
    await security();
    await fill();
    await expect
      .element(dialog().getByLabelText("Code aus der Authenticator-App"))
      .not.toBeInTheDocument();
    await userEvent.click(
      dialog().getByRole("button", { name: "Link senden" }),
    );
    const code = dialog().getByLabelText("Code aus der Authenticator-App");
    await expect.element(code).toBeVisible();
    await userEvent.fill(code, "123456");
    await userEvent.click(
      dialog().getByRole("button", { name: "Link senden" }),
    );
    await expect
      .element(dialog().getByText(/Wir haben einen Link an/))
      .toBeVisible();
    expect(posts()).toEqual([
      { email: NEW, current_password: "geheimgeheim", code: undefined },
      { email: NEW, current_password: "geheimgeheim", code: "123456" },
    ]);
  });

  it("says when the address belongs to another account", async () => {
    mail = false;
    answer = () =>
      Promise.reject(new ApiError("email_taken", 409, "", { email: "taken" }));
    await security();
    await fill();
    await userEvent.click(dialog().getByRole("button", { name: "Weiter" }));
    await userEvent.click(
      dialog().getByRole("button", { name: "Adresse ändern" }),
    );
    await expect
      .element(dialog().getByLabelText("Neue E-Mail-Adresse"))
      .toHaveAccessibleDescription(
        "Diese E-Mail-Adresse ist schon registriert.",
      );
    expect(useSession.getState().user?.email).toBe(lena.email);
  });

  it("says when the new address is the current one", async () => {
    answer = () =>
      Promise.reject(
        new ApiError("validation_failed", 422, "", { email: "unchanged" }),
      );
    await security();
    await fill("Lena@example.test");
    await userEvent.click(
      dialog().getByRole("button", { name: "Link senden" }),
    );
    await expect
      .element(dialog().getByLabelText("Neue E-Mail-Adresse"))
      .toHaveAccessibleDescription("Das ist schon deine E-Mail-Adresse.");
  });
});
