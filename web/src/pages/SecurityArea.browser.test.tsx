import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-80: an account without a password confirms with its provider before
// it types anything, and the dialog that asked opens again on the way back.

const oidc = vi.hoisted(() => ({ start: vi.fn() }));
const ended = vi.hoisted(() => vi.fn(() => Promise.resolve()));
const navigate = vi.hoisted(() => vi.fn(() => Promise.resolve()));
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
  // The API's answer; the tab's own sign-out is session.test.ts's.
  endAccount: ended,
}));
// GEL-291: the servers in the way are handed over or deleted in the dialog.
const owned = vi.hoisted(() => ({
  servers: [] as unknown[],
  details: {} as Record<string, unknown>,
  deleted: vi.fn(),
  transferred: vi.fn(),
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: owned.servers }),
  useServer: (id: string | undefined) => ({
    data: id ? owned.details[id] : undefined,
  }),
  useDeleteServer: () => ({
    isPending: false,
    mutate: (id: string, options?: { onSuccess?: () => void }) => {
      owned.deleted(id);
      options?.onSuccess?.();
    },
  }),
  useTransferServer: (serverId: string) => ({
    isPending: false,
    mutate: (userId: string, options?: { onSuccess?: () => void }) => {
      owned.transferred(serverId, userId);
      options?.onSuccess?.();
    },
  }),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useSearch: () => ({}),
  useNavigate: () => navigate,
}));

import { deletionTermsKey } from "../account/deletion.ts";
import { exportKey } from "../account/export.ts";
import { sessionsKey, type DeviceSession } from "../auth/devices.ts";
import { signInMethodsKey } from "../auth/signInMethods.ts";
import type { SignInMethods } from "../auth/types.ts";
import {
  AccountDataSection,
  LeaveAccountDialog,
  SignInSection,
} from "./SecurityArea.tsx";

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
  two_factor: { available: false, since: null, recovery_codes_left: 0 },
  passkeys: { available: false, registered: [] },
};
const WITH_PASSWORD: SignInMethods = {
  ...WITHOUT_PASSWORD,
  password: true,
  providers: [],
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

async function security(
  sessions: DeviceSession[],
  methods: SignInMethods = WITHOUT_PASSWORD,
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(signInMethodsKey(USER), methods);
  client.setQueryData(sessionsKey(USER), sessions);
  client.setQueryData(exportKey(USER), {
    export: null,
    mail: true,
    max_bytes: 10 * 1024 ** 3,
  });
  client.setQueryData(deletionTermsKey(USER), {
    grace_days: 14,
    due_at: "2027-01-01T12:00:00Z",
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
  asked.mockReset();
  asked.mockResolvedValue(false);
  ended.mockClear();
  navigate.mockClear();
  owned.servers = [];
  owned.details = {};
  owned.deleted.mockReset();
  owned.transferred.mockReset();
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

// GEL-287: deactivating confirms like deleting, then lands on the sign-in
// page that says how to restore the account.
describe("Konto deaktivieren", () => {
  const confirmDialog = () =>
    page.getByRole("dialog", { name: "Konto deaktivieren?" });

  const landsOnSignIn = () =>
    expect
      .poll(() => navigate)
      .toHaveBeenCalledWith({
        to: "/login",
        search: { reason: "deactivated" },
      });

  it("deactivates with the password and lands on the sign-in page", async () => {
    await security(signedIn(60), WITH_PASSWORD);
    await userEvent.click(
      page.getByRole("button", { name: "Konto deaktivieren" }),
    );
    await userEvent.fill(
      confirmDialog().getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(
      confirmDialog().getByRole("button", { name: "Deaktivieren" }),
    );

    expect(ended).toHaveBeenCalledWith(
      { end: "deactivated" },
      { password: "geheimgeheim" },
    );
    await landsOnSignIn();
  });

  it("deactivates an account without a password with its address", async () => {
    await security(signedIn(1));
    await userEvent.click(
      page.getByRole("button", { name: "Konto deaktivieren" }),
    );
    await userEvent.fill(
      confirmDialog().getByLabelText("E-Mail-Adresse"),
      " lena@example.test ",
    );
    await userEvent.click(
      confirmDialog().getByRole("button", { name: "Deaktivieren" }),
    );

    expect(ended).toHaveBeenCalledWith(
      { end: "deactivated" },
      { email: "lena@example.test" },
    );
    await landsOnSignIn();
  });

  it("confirms through the provider first on an old sign-in, and comes back here", async () => {
    await security(signedIn(60));
    await userEvent.click(
      page.getByRole("button", { name: "Konto deaktivieren" }),
    );
    await userEvent.click(
      confirmDialog().getByRole("button", { name: "Mit Google bestätigen" }),
    );
    expect(oidc.start).toHaveBeenCalledWith("google", {
      purpose: "sign_in",
      redirect: "/settings/security?deactivate=1",
    });
    expect(ended).not.toHaveBeenCalled();
  });
});

// GEL-291: deleting waits out the grace period, and the person chooses
// whether their messages stay for others.
describe("Konto löschen with a grace period", () => {
  const confirmDialog = () =>
    page.getByRole("dialog", { name: "Konto endgültig löschen?" });

  it("states the date, sends the choice and lands on the sign-in page with it", async () => {
    await security(signedIn(60), WITH_PASSWORD);
    await userEvent.click(page.getByRole("button", { name: "Konto löschen" }));
    await expect
      .element(
        confirmDialog().getByText(
          "14 Tage lang, bis zum 1. Januar 2027, ist dein Konto nur deaktiviert",
          { exact: false },
        ),
      )
      .toBeVisible();
    await expect
      .element(
        confirmDialog().getByRole("radio", {
          name: "Meine Nachrichten für andere behalten, ohne meinen Namen",
        }),
      )
      .toBeChecked();
    await userEvent.click(
      confirmDialog().getByRole("radio", {
        name: "Meine Nachrichten auch löschen",
      }),
    );
    await userEvent.fill(
      confirmDialog().getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(
      confirmDialog().getByRole("button", { name: "Konto löschen" }),
    );

    expect(ended).toHaveBeenCalledWith(
      { end: "deleted", keepMessages: false },
      { password: "geheimgeheim" },
    );
    await expect
      .poll(() => navigate)
      .toHaveBeenCalledWith({
        to: "/login",
        search: { reason: "deleted", until: "2027-01-01T12:00:00Z" },
      });
  });

  it("keeps the messages when nothing else is chosen", async () => {
    await security(signedIn(60), WITH_PASSWORD);
    await userEvent.click(page.getByRole("button", { name: "Konto löschen" }));
    await userEvent.fill(
      confirmDialog().getByLabelText("Passwort", { exact: true }),
      "geheimgeheim",
    );
    await userEvent.click(
      confirmDialog().getByRole("button", { name: "Konto löschen" }),
    );
    expect(ended).toHaveBeenCalledWith(
      { end: "deleted", keepMessages: true },
      { password: "geheimgeheim" },
    );
  });
});

describe("the servers in the way of Konto löschen", () => {
  const member = (user_id: string, name: string) => ({ user_id, name });
  const OWNED = [
    { id: "s1", name: "Wohnzimmer", member_count: 2 },
    { id: "s2", name: "Werkstatt", member_count: 1 },
  ];

  async function dialogWithServers() {
    owned.details = {
      s1: {
        id: "s1",
        name: "Wohnzimmer",
        owner_id: USER,
        members: [member(USER, "Lena"), member("jonas", "Jonas")],
      },
      s2: {
        id: "s2",
        name: "Werkstatt",
        owner_id: USER,
        members: [member(USER, "Lena")],
      },
    };
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } },
    });
    client.setQueryData(signInMethodsKey(USER), WITH_PASSWORD);
    return render(
      <QueryClientProvider client={client}>
        <LeaveAccountDialog
          userId={USER}
          end="deleted"
          open
          onClose={() => {}}
          initialOwned={OWNED}
        />
      </QueryClientProvider>,
    );
  }
  const list = () => page.getByRole("dialog", { name: "Konto löschen" });
  const row = (name: string) =>
    list().getByRole("listitem").filter({ hasText: name });

  it("deletes a server once its name is typed, and lists the rest", async () => {
    await dialogWithServers();
    await userEvent.click(
      row("Werkstatt").getByRole("button", { name: "Server löschen" }),
    );
    const confirm = page.getByRole("dialog", {
      name: "Server „Werkstatt“ endgültig löschen?",
    });
    const field = confirm.getByLabelText("Name des Servers zur Bestätigung");
    await userEvent.fill(field, "Werk");
    await userEvent.click(
      confirm.getByRole("button", { name: "Server löschen" }),
    );
    await expect
      .element(
        confirm.getByText("Der Name stimmt nicht mit dem des Servers überein."),
      )
      .toBeVisible();
    expect(owned.deleted).not.toHaveBeenCalled();

    await userEvent.fill(field, "Werkstatt");
    await userEvent.click(
      confirm.getByRole("button", { name: "Server löschen" }),
    );

    expect(owned.deleted).toHaveBeenCalledWith("s2");
    await expect.element(list().getByText("Werkstatt")).not.toBeInTheDocument();
    await expect.element(list().getByText("Wohnzimmer")).toBeVisible();
  });

  it("goes on to the confirmation once the last server is handed over", async () => {
    owned.servers = [];
    asked.mockResolvedValue(true);
    await dialogWithServers();
    // Nobody to hand Werkstatt to: it can only be deleted.
    await expect
      .element(row("Werkstatt").getByRole("button", { name: "Übergeben…" }))
      .toBeDisabled();
    await userEvent.click(
      row("Werkstatt").getByRole("button", { name: "Server löschen" }),
    );
    const confirm = page.getByRole("dialog", {
      name: "Server „Werkstatt“ endgültig löschen?",
    });
    await userEvent.fill(
      confirm.getByLabelText("Name des Servers zur Bestätigung"),
      "Werkstatt",
    );
    await userEvent.click(
      confirm.getByRole("button", { name: "Server löschen" }),
    );

    await userEvent.click(
      row("Wohnzimmer").getByRole("button", { name: "Übergeben…" }),
    );
    const transfer = page.getByRole("dialog", { name: "Server übergeben" });
    await expect
      .element(transfer.getByLabelText("Neuer Inhaber"))
      .toHaveValue("jonas");
    await userEvent.click(transfer.getByRole("button", { name: "Übergeben" }));

    expect(owned.transferred).toHaveBeenCalledWith("s1", "jonas");
    await expect
      .element(page.getByRole("dialog", { name: "Konto endgültig löschen?" }))
      .toBeVisible();
    await expect
      .element(page.getByLabelText("Passwort", { exact: true }))
      .toBeVisible();
  });
});
