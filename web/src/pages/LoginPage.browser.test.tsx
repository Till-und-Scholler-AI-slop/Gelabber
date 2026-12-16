import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({
  refusal: null as unknown as Error,
}));
vi.mock("@tanstack/react-router", () => ({
  useSearch: () => ({}),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));
vi.mock("../auth/mail.ts", () => ({ useAccountMailStatus: () => true }));
vi.mock("../auth/providers.ts", () => ({ useAuthProviders: () => [] }));
vi.mock("../auth/session.ts", async (original) => ({
  ...(await original<typeof import("../auth/session.ts")>()),
  login: async () => {
    throw fixture.refusal;
  },
}));

import { ApiError } from "../api/client.ts";
import { LoginPage } from "./LoginPage.tsx";

const REVIEW =
  "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.";

const disabled = (body: Record<string, unknown>) =>
  new ApiError("account_disabled", 403, "disabled", {}, null, {
    error: "account_disabled",
    ...body,
  });

async function signIn(alert = "Dieses Konto ist gesperrt.") {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <LoginPage />
    </QueryClientProvider>,
  );
  await userEvent.fill(
    page.getByLabelText("E-Mail-Adresse"),
    "lena@example.org",
  );
  await userEvent.fill(
    page.getByLabelText("Passwort", { exact: true }),
    "geheimgeheim",
  );
  await userEvent.click(page.getByRole("button", { name: "Anmelden" }));
  await expect.element(page.getByRole("alert")).toHaveTextContent(alert);
}

beforeEach(() => {
  fixture.refusal = disabled({});
});

// GEL-176: the refusal of a disabled account says why, until when and whom
// to ask, then how to ask for a review.
it("names the reason, the end and the contact of a disabled account", async () => {
  fixture.refusal = disabled({
    reason: "Wiederholte Beleidigungen",
    until: "2027-01-31T23:00:00Z",
    contact: "mailto:abuse@example.org",
  });
  await signIn();
  await expect
    .element(page.getByText("Grund: Wiederholte Beleidigungen"))
    .toBeVisible();
  await expect.element(page.getByText(/^Bis \d/)).toBeVisible();
  await expect
    .element(page.getByRole("link", { name: "abuse@example.org" }))
    .toHaveAttribute("href", "mailto:abuse@example.org");
  await expect.element(page.getByText(REVIEW)).toBeVisible();
});

it("points to the imprint when the refusal names nothing more", async () => {
  await signIn();
  await expect.element(page.getByText(/^Grund:/)).not.toBeInTheDocument();
  await expect.element(page.getByText(/^Bis /)).not.toBeInTheDocument();
  await expect
    .element(page.getByRole("link", { name: "Impressum" }))
    .toHaveAttribute("href", "/de/impressum");
  await expect.element(page.getByText(REVIEW)).toBeVisible();
});

it("adds nothing to another refusal", async () => {
  fixture.refusal = new ApiError("invalid_credentials", 401, "wrong");
  await signIn("E-Mail oder Passwort ist falsch.");
  await expect
    .element(page.getByText("Wende dich an den Betreiber:", { exact: false }))
    .not.toBeInTheDocument();
});
