import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { setLocale } from "../i18n/locale.ts";

const fixture = vi.hoisted(() => ({
  confirm: vi.fn<
    (request: { title: string; tone?: string }) => Promise<boolean>
  >(async () => true),
  notify: vi.fn(),
  notifyError: vi.fn(),
  api: {
    disableAccount: vi.fn<
      (
        id: string,
        input: { reason: string; until: string | null },
      ) => Promise<unknown>
    >(async () => ({})),
    enableAccount: vi.fn<(id: string) => Promise<unknown>>(async () => ({})),
    resendConfirmation: vi.fn<(id: string) => Promise<unknown>>(
      async () => ({}),
    ),
    confirmAccount: vi.fn<(id: string) => Promise<unknown>>(async () => ({})),
    turnOffTwoFactor: vi.fn<(id: string) => Promise<unknown>>(async () => ({})),
  },
}));
vi.mock("../components/confirm.ts", () => ({ confirmAction: fixture.confirm }));
vi.mock("../components/toasts.ts", () => ({
  notify: fixture.notify,
  notifyError: fixture.notifyError,
}));
vi.mock("./api.ts", () => fixture.api);

import {
  accountMenuEntries,
  confirmAddress,
  disableRequest,
  enableAccount,
  resendConfirmation,
  turnOffTwoFactor,
  type AccountTarget,
} from "./accountActions.tsx";

const account: AccountTarget = {
  id: "u1",
  name: "Tom",
  email: "tom@example.test",
  status: "active",
  operator: false,
  two_factor: false,
  email_verified: true,
};
const handlers = () => ({
  message: vi.fn(),
  official: vi.fn(),
  disable: vi.fn(),
  enable: vi.fn(),
  resend: vi.fn(),
  confirm: vi.fn(),
});
const labels = (entries: MenuEntry[]) =>
  entries.map((entry) => (entry.kind === "item" ? entry.label : entry.kind));
const pick = (entries: MenuEntry[], label: string) => {
  const entry = entries.find(
    (candidate) => candidate.kind === "item" && candidate.label === label,
  );
  if (entry?.kind !== "item") throw new Error(`no entry ${label}`);
  return entry;
};

beforeEach(() => {
  vi.clearAllMocks();
  fixture.confirm.mockImplementation(async () => true);
});
afterEach(() => setLocale("de", { persist: false }));

describe("account row menu", () => {
  it("offers a message and the disable", () => {
    const on = handlers();
    const entries = accountMenuEntries(account, on);
    expect(labels(entries)).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto sperren",
    ]);
    pick(entries, "Direktnachricht").onSelect();
    pick(entries, "Konto sperren").onSelect();
    expect(on.message).toHaveBeenCalledOnce();
    expect(on.disable).toHaveBeenCalledOnce();
    expect(pick(entries, "Konto sperren").danger).toBe(true);
  });

  it("enables a disabled account", () => {
    const on = handlers();
    const entries = accountMenuEntries({ ...account, status: "disabled" }, on);
    expect(labels(entries)).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto entsperren",
    ]);
    pick(entries, "Konto entsperren").onSelect();
    expect(on.enable).toHaveBeenCalledOnce();
  });

  it("deletes any account but an operator's and your own (GEL-179)", () => {
    const on = { ...handlers(), remove: vi.fn() };
    const entries = accountMenuEntries(account, on);
    expect(labels(entries)).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto sperren",
      "Konto löschen",
    ]);
    expect(pick(entries, "Konto löschen").danger).toBe(true);
    pick(entries, "Konto löschen").onSelect();
    expect(on.remove).toHaveBeenCalledOnce();
    expect(
      labels(accountMenuEntries({ ...account, status: "disabled" }, on)),
    ).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto entsperren",
      "Konto löschen",
    ]);
    expect(
      labels(accountMenuEntries({ ...account, operator: true }, on)),
    ).toEqual(["Direktnachricht", "Offizielle Nachricht senden"]);
    // Your own row has no handler for it.
    expect(
      labels(accountMenuEntries(account, { ...on, remove: undefined })),
    ).not.toContain("Konto löschen");
  });

  it("never disables an operator, and has nothing for your own row", () => {
    expect(
      labels(accountMenuEntries({ ...account, operator: true }, handlers())),
    ).toEqual(["Direktnachricht", "Offizielle Nachricht senden"]);
    expect(
      accountMenuEntries(
        { ...account, operator: true },
        { ...handlers(), message: undefined, official: undefined },
      ),
    ).toEqual([]);
  });

  it("turns an authenticator app off only where one is on (GEL-258)", () => {
    const on = { ...handlers(), twoFactorOff: vi.fn() };
    const label = "Authenticator-App ausschalten";
    expect(labels(accountMenuEntries(account, on))).not.toContain(label);
    pick(
      accountMenuEntries({ ...account, two_factor: true }, on),
      label,
    ).onSelect();
    expect(on.twoFactorOff).toHaveBeenCalledOnce();
    // Your own row has no handler for it.
    expect(
      labels(accountMenuEntries({ ...account, two_factor: true }, handlers())),
    ).not.toContain(label);
  });

  it("writes an official message to any account (GEL-191)", () => {
    const on = handlers();
    pick(
      accountMenuEntries({ ...account, status: "disabled" }, on),
      "Offizielle Nachricht senden",
    ).onSelect();
    expect(on.official).toHaveBeenCalledOnce();
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    expect(labels(accountMenuEntries(account, handlers()))).toEqual([
      "Direct message",
      "Send official message",
      "separator",
      "Disable account",
    ]);
  });

  it("helps an address that was never confirmed (GEL-40)", () => {
    const on = handlers();
    const unconfirmed = {
      ...account,
      status: "unconfirmed" as const,
      email_verified: false,
    };
    const entries = accountMenuEntries(unconfirmed, on);
    expect(labels(entries)).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Bestätigungslink senden",
      "Adresse als bestätigt markieren",
      "separator",
      "Konto sperren",
    ]);
    pick(entries, "Bestätigungslink senden").onSelect();
    pick(entries, "Adresse als bestätigt markieren").onSelect();
    expect(on.resend).toHaveBeenCalledOnce();
    expect(on.confirm).toHaveBeenCalledOnce();
    // A pending registration gets the link but is never marked confirmed:
    // its password may be a stranger's.
    expect(
      labels(accountMenuEntries({ ...unconfirmed, status: "pending" }, on)),
    ).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Bestätigungslink senden",
      "separator",
      "Konto sperren",
    ]);
    expect(
      labels(
        accountMenuEntries(
          { ...unconfirmed, status: "pending" },
          { ...on, resend: undefined },
        ),
      ),
    ).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto sperren",
    ]);
    // Without account mail there is nothing to send.
    expect(
      labels(accountMenuEntries(unconfirmed, { ...on, resend: undefined })),
    ).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Adresse als bestätigt markieren",
      "separator",
      "Konto sperren",
    ]);
    // A disabled account gets neither: its links would not sign it in.
    expect(
      labels(accountMenuEntries({ ...unconfirmed, status: "disabled" }, on)),
    ).toEqual([
      "Direktnachricht",
      "Offizielle Nachricht senden",
      "separator",
      "Konto entsperren",
    ]);
  });
});

describe("account actions", () => {
  it("disables with the reason and end from the dialog (GEL-176)", async () => {
    const refresh = vi.fn();
    const request = disableRequest(account, refresh);
    expect(request).toMatchObject({
      title: "Tom sperren?",
      label: "Grund",
      hint: "Die betroffene Person sieht diesen Grund und bekommt ihn per E-Mail.",
      field: "reason",
      required: true,
      until: true,
      danger: true,
      confirmLabel: "Konto sperren",
    });
    await request.submit("Spam", null, false);
    expect(fixture.api.disableAccount).toHaveBeenLastCalledWith("u1", {
      reason: "Spam",
      until: null,
    });
    await request.submit("Spam", "2027-01-31T23:00:00.000Z", false);
    expect(fixture.api.disableAccount).toHaveBeenLastCalledWith("u1", {
      reason: "Spam",
      until: "2027-01-31T23:00:00.000Z",
    });
    // GEL-191: the notice also goes to the app when asked for.
    expect(request.officialMessage).toBe(true);
    await request.submit("Spam", null, true);
    expect(fixture.api.disableAccount).toHaveBeenLastCalledWith("u1", {
      reason: "Spam",
      until: null,
      message: true,
    });
    expect(fixture.notify).toHaveBeenCalledWith("Tom ist gesperrt.");
    expect(refresh).toHaveBeenCalledTimes(3);
  });

  it("keeps the disable dialog's error for the dialog", async () => {
    const refresh = vi.fn();
    fixture.api.disableAccount.mockRejectedValueOnce(new Error("403"));
    await expect(
      disableRequest(account, refresh).submit("Spam", null, false),
    ).rejects.toThrow();
    expect(fixture.notify).not.toHaveBeenCalled();
    expect(refresh).toHaveBeenCalledOnce();
  });

  it("enables only after a neutral question", async () => {
    const refresh = vi.fn();
    fixture.confirm.mockImplementation(async () => false);
    expect(await enableAccount(account, refresh)).toBe(false);
    expect(fixture.api.enableAccount).not.toHaveBeenCalled();

    fixture.confirm.mockImplementation(async () => true);
    expect(await enableAccount(account, refresh)).toBe(true);
    expect(fixture.confirm).toHaveBeenLastCalledWith(
      expect.objectContaining({ title: "Tom entsperren?", tone: "neutral" }),
    );
    expect(fixture.api.enableAccount).toHaveBeenCalledWith("u1");
    expect(fixture.notify).toHaveBeenCalledWith("Tom ist entsperrt.");
    expect(refresh).toHaveBeenCalledOnce();
  });

  it("resends the confirmation mail after a neutral question", async () => {
    const refresh = vi.fn();
    expect(await resendConfirmation(account, refresh)).toBe(true);
    expect(fixture.confirm).toHaveBeenLastCalledWith(
      expect.objectContaining({
        title: "Bestätigungslink an Tom senden?",
        tone: "neutral",
      }),
    );
    expect(fixture.api.resendConfirmation).toHaveBeenCalledWith("u1");
    expect(fixture.notify).toHaveBeenCalledWith(
      "Bestätigungslink an Tom ist unterwegs.",
    );
    expect(refresh).toHaveBeenCalledOnce();
  });

  it("marks an address confirmed only after saying what that vouches for", async () => {
    const refresh = vi.fn();
    fixture.confirm.mockImplementation(async () => false);
    expect(await confirmAddress(account, refresh)).toBe(false);
    expect(fixture.api.confirmAccount).not.toHaveBeenCalled();
    const question = fixture.confirm.mock.lastCall?.[0] as {
      title: string;
      message: string;
    };
    expect(question.title).toBe("Adresse von Tom als bestätigt markieren?");
    expect(question.message).toContain("Passwort");

    fixture.confirm.mockImplementation(async () => true);
    expect(await confirmAddress(account, refresh)).toBe(true);
    expect(fixture.api.confirmAccount).toHaveBeenCalledWith("u1");
    expect(fixture.notify).toHaveBeenCalledWith(
      "Die Adresse von Tom gilt als bestätigt.",
    );
  });

  it("turns an authenticator app off only after asking (GEL-258)", async () => {
    const refresh = vi.fn();
    fixture.confirm.mockImplementation(async () => false);
    expect(await turnOffTwoFactor(account, refresh)).toBe(false);
    expect(fixture.api.turnOffTwoFactor).not.toHaveBeenCalled();

    fixture.confirm.mockImplementation(async () => true);
    expect(await turnOffTwoFactor(account, refresh)).toBe(true);
    expect(fixture.api.turnOffTwoFactor).toHaveBeenCalledWith("u1");
    expect(fixture.notify).toHaveBeenCalledWith(
      "Die Authenticator-App von Tom ist ausgeschaltet.",
    );
    expect(refresh).toHaveBeenCalledOnce();
  });

  it("names what did not happen when enabling fails", async () => {
    const error = new Error("down");
    fixture.api.enableAccount.mockRejectedValueOnce(error);
    expect(await enableAccount(account, vi.fn())).toBe(false);
    expect(fixture.notifyError).toHaveBeenCalledWith(
      error,
      "Konto nicht entsperrt.",
      "Das Konto gibt es nicht mehr.",
    );
  });
});
