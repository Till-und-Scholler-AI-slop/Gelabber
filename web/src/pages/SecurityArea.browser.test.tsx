import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-80: an account without a password confirms with its provider before
// it types anything, and the dialog that asked opens again on the way back.

const oidc = vi.hoisted(() => ({ start: vi.fn() }));
const asked = vi.hoisted(() => vi.fn(() => Promise.resolve(false)));
vi.mock("../components/confirm.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../components/confirm.ts")>()),
  confirmAction: asked,
}));
vi.mock("../auth/session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/session.ts")>()),
  // The page would leave for the provider; the test only reads where to.
  startOidc: (...args: unknown[]) => {
    oidc.start(...args);
    return new Promise(() => {});
  },
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useSearch: () => ({}),
  useNavigate: () => () => Promise.resolve(),
}));

import { exportKey } from "../account/export.ts";
import { sessionsKey, type DeviceSession } from "../auth/devices.ts";
import { signInMethodsKey } from "../auth/signInMethods.ts";
import type { SignInMethods } from "../auth/types.ts";
import { AccountDataSection, SignInSection } from "./SecurityArea.tsx";

const USER = "00000000-0000-0000-0000-000000000001";
const WITHOUT_PASSWORD: SignInMethods = {
  password: false,
  providers: [
    {
      id: "google",
      name: "Google",
      configured: true,
      connected: { email: "lena@example.test", since: "2026-11-10T10:00:00Z" },
    },
  ],
};

/** This device, signed in `minutes` ago. */
const signedIn = (minutes: number): DeviceSession[] => [
  {
    id: "00000000-0000-0000-0000-0000000000a1",
    client: "chrome",
    os: "linux",
    version: null,
    created_at: new Date(Date.now() - minutes * 60_000).toISOString(),
    last_used_at: new Date().toISOString(),
    current: true,
    new: false,
  },
];

async function security(sessions: DeviceSession[]) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(signInMethodsKey(USER), WITHOUT_PASSWORD);
  client.setQueryData(sessionsKey(USER), sessions);
  client.setQueryData(exportKey(USER), {
    export: null,
    mail: true,
    max_bytes: 10 * 1024 ** 3,
  });
  return render(
    <QueryClientProvider client={client}>
      <SignInSection userId={USER} />
      <AccountDataSection userId={USER} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  oidc.start.mockReset();
  asked.mockClear();
});

describe("Festlegen on an account without a password", () => {
  it("asks for the fresh sign-in first when this one is old", async () => {
    await security(signedIn(60));
    await userEvent.click(page.getByRole("button", { name: "Festlegen" }));
    const dialog = page.getByRole("dialog", { name: "Passwort festlegen" });
    await expect.element(dialog).toBeVisible();
    await expect
      .element(dialog.getByLabelText("Neues Passwort"))
      .not.toBeInTheDocument();
    await userEvent.click(
      dialog.getByRole("button", { name: "Mit Google bestätigen" }),
    );
    expect(oidc.start).toHaveBeenCalledWith("google", {
      purpose: "sign_in",
      redirect: "/settings/security?set_password=1",
    });
  });

  it("asks for the password at once after a recent sign-in", async () => {
    await security(signedIn(1));
    await userEvent.click(page.getByRole("button", { name: "Festlegen" }));
    const dialog = page.getByRole("dialog", { name: "Passwort festlegen" });
    await expect.element(dialog.getByLabelText("Neues Passwort")).toBeVisible();
    await expect
      .element(dialog.getByRole("button", { name: "Mit Google bestätigen" }))
      .not.toBeInTheDocument();
  });
});

describe("Konto löschen on an account without a password", () => {
  it("asks for the fresh sign-in before the address when this one is old", async () => {
    await security(signedIn(60));
    await userEvent.click(page.getByRole("button", { name: "Konto löschen" }));
    const dialog = page.getByRole("dialog", {
      name: "Konto endgültig löschen?",
    });
    await expect.element(dialog).toBeVisible();
    await expect
      .element(dialog.getByLabelText("E-Mail-Adresse"))
      .not.toBeInTheDocument();
    await userEvent.click(
      dialog.getByRole("button", { name: "Mit Google bestätigen" }),
    );
    expect(oidc.start).toHaveBeenCalledWith("google", {
      purpose: "sign_in",
      redirect: "/settings/security?delete=1",
    });
  });
});

describe("Trennen without a password", () => {
  it("says why it is off, by keyboard and by pointer, and does nothing", async () => {
    await security(signedIn(1));
    const disconnect = page.getByRole("button", { name: "Trennen" });
    await expect.element(disconnect).toHaveAttribute("aria-disabled", "true");
    await userEvent.hover(disconnect);
    await expect
      .element(page.getByText("Erst ein Passwort festlegen"))
      .toBeVisible();
    // Playwright waits for an aria-disabled button to be enabled.
    await userEvent.click(disconnect, { force: true });
    expect(asked).not.toHaveBeenCalled();

    await userEvent.unhover(disconnect);
    await userEvent.click(page.getByRole("heading", { name: "Anmeldung" }));
    // Tab from Festlegen reaches it: it stays focusable while it is off.
    (
      page.getByRole("button", { name: "Festlegen" }).element() as HTMLElement
    ).focus();
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(disconnect.element());
    await expect
      .element(page.getByText("Erst ein Passwort festlegen"))
      .toBeVisible();
  });
});
