import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({
  refusal: null as unknown as Error,
  search: {} as Record<string, unknown>,
  login: vi.fn(),
  startOidc: vi.fn(),
  navigate: vi.fn(() => Promise.resolve()),
  accounts: [] as Record<string, unknown>[],
  switched: [] as string[],
  // GEL-266: the new device's code, its polls, and the 2 s between them,
  // which pass when a test releases them.
  start: vi.fn(),
  poll: vi.fn(),
  ticks: [] as (() => void)[],
}));
vi.mock("@tanstack/react-router", () => ({
  useSearch: () => fixture.search,
  useNavigate: () => fixture.navigate,
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));
vi.mock("../auth/mail.ts", () => ({ useAccountMailStatus: () => true }));
vi.mock("../auth/providers.ts", () => ({
  useAuthProviders: () => [],
  usePasskeySignIn: () => false,
}));
vi.mock("../auth/session.ts", async (original) => ({
  ...(await original<typeof import("../auth/session.ts")>()),
  login: fixture.login,
  startOidc: fixture.startOidc,
  switchAccount: async (id: string) => {
    fixture.switched.push(id);
  },
  pollDeviceSignIn: fixture.poll,
}));
vi.mock("../auth/deviceSignIn.ts", async (original) => ({
  ...(await original<typeof import("../auth/deviceSignIn.ts")>()),
  startDeviceSignIn: fixture.start,
  DEFAULT_CLOCK: {
    wait: (_ms: number, signal: AbortSignal) =>
      new Promise<void>((resolve, reject) => {
        fixture.ticks.push(resolve);
        signal.addEventListener("abort", () => reject(signal.reason as Error));
      }),
    now: () => 0,
  },
}));
vi.mock("../auth/accounts.ts", () => ({
  useAccounts: () => ({ data: { accounts: fixture.accounts, max: 5 } }),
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

async function showLogin() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <LoginPage />
    </QueryClientProvider>,
  );
}

async function submit() {
  await userEvent.fill(
    page.getByLabelText("E-Mail-Adresse"),
    "lena@example.org",
  );
  await userEvent.fill(
    page.getByLabelText("Passwort", { exact: true }),
    "geheimgeheim",
  );
  await userEvent.click(page.getByRole("button", { name: "Anmelden" }));
}

async function signIn(alert = "Dieses Konto ist gesperrt.") {
  await showLogin();
  await submit();
  await expect.element(page.getByRole("alert")).toHaveTextContent(alert);
}

beforeEach(() => {
  fixture.refusal = disabled({});
  fixture.search = {};
  fixture.login.mockReset();
  fixture.login.mockImplementation(async () => {
    throw fixture.refusal;
  });
  fixture.startOidc.mockReset();
  fixture.navigate.mockClear();
  fixture.accounts = [];
  fixture.switched = [];
  fixture.start.mockReset();
  fixture.poll.mockReset();
  fixture.ticks = [];
});

// GEL-281: an account still signed in here is one click away, no password.
it("continues as an account still signed in on this browser", async () => {
  fixture.accounts = [
    {
      id: "u2",
      name: "Verein",
      username: "verein",
      avatar_url: null,
      avatar_decoration: null,
      accent_color: null,
      current: false,
      push: false,
    },
  ];
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <LoginPage />
    </QueryClientProvider>,
  );
  const accounts = page.getByRole("region", { name: "Angemeldete Konten" });
  await expect.element(accounts.getByText("@verein")).toBeVisible();
  await userEvent.click(
    accounts.getByRole("button", { name: "Weiter als Verein" }),
  );
  await expect.poll(() => fixture.switched).toEqual(["u2"]);
});

it("shows no account list while none waits here", async () => {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <LoginPage />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: "Anmelden" }))
    .toBeVisible();
  await expect
    .element(page.getByRole("region", { name: "Angemeldete Konten" }))
    .not.toBeInTheDocument();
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

// GEL-287: a deactivated account is asked whether to restore it; only
// "Konto wiederherstellen" sends the sign-in again, with `restore`.
describe("signing in to a deactivated account", () => {
  const RESTORE = "Konto wiederherstellen";
  const restoreDialog = () =>
    page.getByRole("dialog", { name: "Dein Konto ist deaktiviert" });

  beforeEach(() => {
    fixture.refusal = new ApiError(
      "account_deactivated",
      403,
      "This account is deactivated.",
    );
  });

  it("restores it by sending the same password sign-in with restore", async () => {
    await showLogin();
    await submit();
    await expect.element(restoreDialog()).toBeVisible();
    await expect
      .element(
        restoreDialog().getByText(
          "Stelle es wieder her, um Gelabber weiter zu nutzen. Danach ist alles wie vorher.",
        ),
      )
      .toBeVisible();
    fixture.login.mockResolvedValue({ id: "u1" });

    await userEvent.click(
      restoreDialog().getByRole("button", { name: RESTORE }),
    );

    expect(fixture.login).toHaveBeenCalledTimes(2);
    expect(fixture.login.mock.calls[0]).toEqual([
      "lena@example.org",
      "geheimgeheim",
      { restore: undefined },
    ]);
    expect(fixture.login.mock.calls[1]).toEqual([
      "lena@example.org",
      "geheimgeheim",
      { restore: true },
    ]);
    await expect.poll(() => fixture.navigate).toHaveBeenCalled();
  });

  it("sends nothing on Abbrechen and leaves the form as it was", async () => {
    await showLogin();
    await submit();
    await userEvent.click(
      restoreDialog().getByRole("button", { name: "Abbrechen" }),
    );

    await expect.element(restoreDialog()).not.toBeInTheDocument();
    expect(fixture.login).toHaveBeenCalledTimes(1);
    await expect
      .element(page.getByLabelText("E-Mail-Adresse"))
      .toHaveValue("lena@example.org");
    await expect
      .element(page.getByLabelText("Passwort", { exact: true }))
      .toHaveValue("geheimgeheim");
    await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
  });

  it("starts the provider's sign-in again with restore", async () => {
    fixture.search = {
      oidc_error: "account_deactivated",
      provider: "google",
      redirect: "/s/abc",
    };
    fixture.startOidc.mockReturnValue(new Promise(() => {}));
    await showLogin();
    await expect.element(restoreDialog()).toBeVisible();

    await userEvent.click(
      restoreDialog().getByRole("button", { name: RESTORE }),
    );

    expect(fixture.startOidc).toHaveBeenCalledWith("google", {
      purpose: "sign_in",
      redirect: "/s/abc",
      restore: true,
    });
    expect(fixture.login).not.toHaveBeenCalled();
  });

  it("does not start the provider again on Abbrechen", async () => {
    fixture.search = { oidc_error: "account_deactivated", provider: "google" };
    await showLogin();
    await userEvent.click(
      restoreDialog().getByRole("button", { name: "Abbrechen" }),
    );

    await expect.element(restoreDialog()).not.toBeInTheDocument();
    expect(fixture.startOidc).not.toHaveBeenCalled();
    await expect
      .element(page.getByText("Dieses Konto ist deaktiviert."))
      .toBeVisible();
  });

  it("says why after deactivating here", async () => {
    fixture.search = { reason: "deactivated" };
    await showLogin();
    await expect
      .element(page.getByRole("status").first())
      .toHaveTextContent(
        "Dein Konto ist deaktiviert. Melde dich an, um es wiederherzustellen.",
      );
    await expect.element(restoreDialog()).not.toBeInTheDocument();
  });
});

// GEL-291: an account whose deletion waits is refused the same way, with
// the date; restoring it cancels the deletion.
describe("signing in to an account scheduled for deletion", () => {
  const deletionDialog = () =>
    page.getByRole("dialog", { name: "Dein Konto wird gelöscht" });
  const LEAD =
    "Am 1. Januar 2027 wird es endgültig gelöscht. Stellst du es jetzt wieder her, ist alles wie vorher.";

  it("names the date and restores it with the same password sign-in", async () => {
    fixture.refusal = new ApiError(
      "account_deactivated",
      403,
      "This account is scheduled for deletion.",
      {},
      null,
      { error: "account_deactivated", until: "2027-01-01T12:00:00Z" },
    );
    await showLogin();
    await submit();
    await expect.element(deletionDialog().getByText(LEAD)).toBeVisible();
    fixture.login.mockResolvedValue({ id: "u1" });

    await userEvent.click(
      deletionDialog().getByRole("button", { name: "Konto wiederherstellen" }),
    );

    expect(fixture.login.mock.calls[1]).toEqual([
      "lena@example.org",
      "geheimgeheim",
      { restore: true },
    ]);
  });

  it("names the date a provider sign-in came back with", async () => {
    fixture.search = {
      oidc_error: "account_deactivated",
      provider: "google",
      until: "2027-01-01T12:00:00Z",
    };
    fixture.startOidc.mockReturnValue(new Promise(() => {}));
    await showLogin();
    await expect.element(deletionDialog().getByText(LEAD)).toBeVisible();

    await userEvent.click(
      deletionDialog().getByRole("button", { name: "Konto wiederherstellen" }),
    );
    expect(fixture.startOidc).toHaveBeenCalledWith("google", {
      purpose: "sign_in",
      redirect: undefined,
      restore: true,
    });
  });
});

// GEL-266: the code a signed-in device approves, and the sign-in after it.
describe("signing in with another device", () => {
  const ticket = (code: string) => ({
    code,
    secret: `secret-${code}`,
    expiresAt: Number.POSITIVE_INFINITY,
  });
  const ADA = { id: "u1", name: "Ada" };

  async function openPanel() {
    await showLogin();
    await userEvent.click(
      page.getByRole("button", { name: "Mit anderem Gerät anmelden" }),
    );
  }

  /** The 2 s until the next poll pass. */
  async function nextPoll() {
    await expect.poll(() => fixture.ticks.length).toBeGreaterThan(0);
    fixture.ticks.shift()?.();
  }

  it("shows the code and its QR code, and signs in once it was approved", async () => {
    fixture.search = { redirect: "/s/1" };
    fixture.start.mockResolvedValue(ticket("ABCD2345"));
    fixture.poll.mockResolvedValue(ADA);
    await openPanel();
    await expect.element(page.getByText("ABCD-2345")).toBeVisible();
    await expect
      .element(page.getByRole("img", { name: "QR-Code mit dem Code" }))
      .toBeVisible();
    expect(fixture.navigate).not.toHaveBeenCalled();

    await nextPoll();
    await expect
      .poll(() => fixture.navigate.mock.calls)
      .toEqual([[{ href: "/s/1", replace: true }]]);
    expect(fixture.poll).toHaveBeenCalledWith("secret-ABCD2345");
  });

  it("shows a new code when the old one no longer works", async () => {
    fixture.start
      .mockResolvedValueOnce(ticket("ABCD2345"))
      .mockResolvedValueOnce(ticket("WXYZ6789"));
    fixture.poll.mockResolvedValueOnce("expired").mockResolvedValue("pending");
    await openPanel();
    await expect.element(page.getByText("ABCD-2345")).toBeVisible();

    await nextPoll();
    await expect.element(page.getByText("WXYZ-6789")).toBeVisible();
    await expect.element(page.getByText("ABCD-2345")).not.toBeInTheDocument();
    expect(fixture.navigate).not.toHaveBeenCalled();
  });

  it("says why no code came, and gets one on request", async () => {
    fixture.start
      .mockRejectedValueOnce(
        new ApiError("rate_limited", 429, "slow down", {}, 30),
      )
      .mockResolvedValueOnce(ticket("ABCD2345"));
    await openPanel();
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.",
      );
    await userEvent.click(
      page.getByRole("button", { name: "Erneut versuchen" }),
    );
    await expect.element(page.getByText("ABCD-2345")).toBeVisible();
  });

  it("stops asking once the panel is closed", async () => {
    fixture.start.mockResolvedValue(ticket("ABCD2345"));
    fixture.poll.mockResolvedValue(ADA);
    await openPanel();
    await expect.element(page.getByText("ABCD-2345")).toBeVisible();
    await expect.poll(() => fixture.ticks.length).toBe(1);

    await userEvent.click(
      page.getByRole("button", { name: "Zurück zur Anmeldung" }),
    );
    await expect.element(page.getByLabelText("E-Mail-Adresse")).toBeVisible();
    // The wait the closed panel was in has ended; letting it pass asks
    // nothing.
    for (const pass of fixture.ticks) pass();
    await expect
      .element(page.getByRole("button", { name: "Mit anderem Gerät anmelden" }))
      .toBeVisible();
    expect(fixture.poll).not.toHaveBeenCalled();
    expect(fixture.navigate).not.toHaveBeenCalled();
  });
});
