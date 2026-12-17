import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const register = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({
  useSearch: () => ({}),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));
vi.mock("../auth/providers.ts", () => ({ useAuthProviders: () => [] }));
vi.mock("../auth/registration.ts", async (original) => ({
  ...(await original<typeof import("../auth/registration.ts")>()),
  useRegistrationMode: () => "open",
}));
vi.mock("../auth/session.ts", async (original) => ({
  ...(await original<typeof import("../auth/session.ts")>()),
  register,
}));

import { ApiError } from "../api/client.ts";
import { RegisterPage } from "./RegisterPage.tsx";

const name = () => page.getByLabelText("Name", { exact: true });
const username = () => page.getByLabelText("Benutzername");
const submit = () => page.getByRole("button", { name: "Registrieren" }).click();

beforeEach(async () => {
  register.mockReset();
  register.mockResolvedValue({ id: "u1" });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RegisterPage />
    </QueryClientProvider>,
  );
  await page.getByLabelText("E-Mail-Adresse").fill("lena@example.org");
  await page.getByLabelText("Passwort", { exact: true }).fill("geheimgeheim");
});

describe("the username at registration (GEL-269)", () => {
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
