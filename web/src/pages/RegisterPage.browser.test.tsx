import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const register = vi.hoisted(() => vi.fn());
const login = vi.hoisted(() => vi.fn());
const instance = vi.hoisted(() => ({ minAge: null as number | null }));
vi.mock("@tanstack/react-router", () => ({
  useSearch: () => ({}),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));
vi.mock("../auth/providers.ts", () => ({
  useAuthProviders: () => [],
  usePasskeySignIn: () => false,
}));
vi.mock("../auth/registration.ts", async (original) => ({
  ...(await original<typeof import("../auth/registration.ts")>()),
  useRegistrationMode: () => "open",
  useMinAge: () => instance.minAge,
}));
vi.mock("../auth/session.ts", async (original) => ({
  ...(await original<typeof import("../auth/session.ts")>()),
  register,
  login,
}));

import { ApiError } from "../api/client.ts";
import { MailSent, RegisterPage } from "./RegisterPage.tsx";

const name = () => page.getByLabelText("Name", { exact: true });
const username = () => page.getByLabelText("Benutzername");
const next = () => page.getByRole("button", { name: "Weiter" }).click();
const submit = () =>
  page.getByRole("button", { name: "Konto anlegen" }).click();

/** At the second step, the name. */
async function mount(minAge: number | null = null) {
  instance.minAge = minAge;
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RegisterPage />
    </QueryClientProvider>,
  );
  await page.getByLabelText("E-Mail-Adresse").fill("lena@example.org");
  await page.getByLabelText("Passwort", { exact: true }).fill("geheimgeheim");
  await next();
  await expect.element(name()).toHaveFocus();
}

describe("the two steps", () => {
  it("asks for the name only once address and password can be used", async () => {
    await mount();
    await page.getByRole("button", { name: "Zurück" }).click();
    const email = page.getByLabelText("E-Mail-Adresse");
    await expect.element(email).toHaveValue("lena@example.org");
    await email.fill("lena@");
    await next();
    await expect.element(email).toHaveAttribute("aria-invalid", "true");
    await expect.element(name()).not.toBeInTheDocument();
    await email.fill("lena@example.org");
    await next();
    await name().fill("Lena");
    await submit();
    await expect
      .poll(() => register.mock.calls[0]?.slice(0, 4))
      .toEqual(["lena@example.org", "geheimgeheim", "Lena", "lena"]);
  });
});

beforeEach(() => {
  register.mockReset();
  register.mockResolvedValue({ id: "u1" });
});

describe("the username at registration (GEL-269)", () => {
  beforeEach(() => mount());

  it("follows the name and is sent as suggested", async () => {
    await name().fill("Lena Müller");
    await expect.element(username()).toHaveValue("lena.mueller");
    await submit();
    await expect.poll(() => register.mock.calls[0]?.[3]).toBe("lena.mueller");
  });

  it("stays as edited, and follows the name again once emptied", async () => {
    await name().fill("Lena");
    await username().fill("@Lenchen");
    await name().fill("Lena M");
    await expect.element(username()).toHaveValue("@Lenchen");
    await submit();
    await expect.poll(() => register.mock.calls[0]?.[3]).toBe("lenchen");

    await username().fill("");
    await expect.element(username()).toHaveValue("");
    await name().fill("Lena Mai");
    await expect.element(username()).toHaveValue("lena.mai");
  });

  it("says at the field that it is taken, or cannot be one", async () => {
    register.mockRejectedValue(
      new ApiError("validation_failed", 422, "", { username: "taken" }),
    );
    await name().fill("Lena");
    await submit();
    await expect
      .element(username())
      .toHaveAccessibleDescription("Dieser Benutzername ist vergeben.");

    await username().fill("l");
    await submit();
    await expect
      .element(username())
      .toHaveAccessibleDescription("Mindestens 2 Zeichen.");
    expect(register).toHaveBeenCalledOnce();
  });
});

describe("what a new account agrees to (GEL-251)", () => {
  const password = () => page.getByLabelText("Passwort", { exact: true });
  const age = () => page.getByLabelText("Ich bin mindestens 16 Jahre alt");

  it("goes back to the password that is too common", async () => {
    await mount();
    register.mockRejectedValue(
      new ApiError("validation_failed", 422, "", { password: "too_common" }),
    );
    await name().fill("Lena");
    await submit();
    await expect
      .element(password())
      .toHaveAccessibleDescription(
        "Dieses Passwort ist zu verbreitet. Wähle ein anderes.",
      );
  });

  it("sends nothing until the minimum age is confirmed, then sends it", async () => {
    await mount(16);
    await name().fill("Lena");
    await submit();
    await expect
      .element(age())
      .toHaveAccessibleDescription(
        "Bestätige dein Alter, um ein Konto anzulegen.",
      );
    await expect.element(age()).toHaveFocus();
    expect(register).not.toHaveBeenCalled();

    await age().click();
    await submit();
    await expect
      .poll(() => register.mock.calls[0]?.[5])
      .toEqual({ accept_terms: false, age_confirmed: true });
  });

  it("confirms no age where none is asked", async () => {
    await mount();
    await name().fill("Lena");
    await submit();
    await expect
      .poll(() => register.mock.calls[0]?.[5])
      .toEqual({ accept_terms: false, age_confirmed: false });
  });
});

it("says why a confirmed address could not sign in yet", async () => {
  login.mockRejectedValue(
    new ApiError("internal", 500, "", {}, null, {
      error: "internal",
      request_id: "0123456789abcdef",
    }),
  );
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MailSent
        email="lena@example.org"
        password="geheimgeheim"
        redirect={undefined}
        onOtherAddress={() => {}}
      />
    </QueryClientProvider>,
  );
  await page.getByRole("button", { name: "Ich habe bestätigt" }).click();
  await expect
    .element(
      page.getByText("Etwas ist schiefgelaufen. Referenz: 0123456789abcdef"),
    )
    .toBeVisible();
});
