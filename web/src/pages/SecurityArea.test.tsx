import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { DeviceSession } from "../auth/devices.ts";
import type { SignInMethods } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";

const fixture = vi.hoisted(() => ({ search: {} as Record<string, unknown> }));
vi.mock("@tanstack/react-router", () => ({
  useSearch: () => fixture.search,
  useNavigate: () => () => Promise.resolve(),
  Link: ({
    children,
    to,
    params,
    hash,
    className,
  }: {
    children: ReactNode;
    to: string;
    params?: Record<string, string>;
    hash?: string;
    className?: string;
  }) => (
    <a
      href={`${Object.entries(params ?? {}).reduce(
        (path, [key, value]) => path.replace(`$${key}`, value),
        to,
      )}${hash ? `#${hash}` : ""}`}
      className={className}
    >
      {children}
    </a>
  ),
}));

import {
  EVERYTHING,
  exportKey,
  type ExportStatus,
  type ExportView,
} from "../account/export.ts";
import { deletionTermsKey } from "../account/deletion.ts";
import { sessionsKey } from "../auth/devices.ts";
import { signInMethodsKey } from "../auth/signInMethods.ts";
import {
  AccountDataSection,
  ChangePasswordDialog,
  ConnectProviderDialog,
  DevicesSection,
  LeaveAccountDialog,
  OtherDeviceRow,
  OtherDevicesRow,
  SetPasswordDialog,
  SignOutDialog,
  SignInSection,
} from "./SecurityArea.tsx";

const USER = "00000000-0000-0000-0000-000000000001";
const GOOGLE = { id: "google", name: "Google" };
const CONNECTED = {
  ...GOOGLE,
  configured: true,
  connected: { email: "lena@example.test", since: "2026-11-10T10:00:00Z" },
};
const OPEN = { ...GOOGLE, configured: true, connected: null };

/** An account without a second factor or a passkey. */
type Methods = Pick<SignInMethods, "password" | "providers">;

function wrap(
  children: ReactNode,
  methods?: Methods,
  prepare?: (client: QueryClient) => void,
): string {
  const client = new QueryClient();
  if (methods)
    client.setQueryData(signInMethodsKey(USER), {
      ...methods,
      two_factor: { available: false, since: null, recovery_codes_left: 0 },
      passkeys: { available: false, registered: [] },
    } satisfies SignInMethods);
  prepare?.(client);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  );
}

const section = (methods?: Methods) =>
  wrap(<SignInSection userId={USER} />, methods);

/** The row whose title is `title`, as markup. */
function row(html: string, title: string): string {
  const rows = html.split('<li class="settings-action-row">').slice(1);
  const found = rows.find((r) => r.includes(`>${title}<`));
  if (!found) throw new Error(`no row ${title}`);
  return found.slice(0, found.indexOf("</li>"));
}

/** The text of the row's button, and whether it is disabled, natively or
 * as `aria-disabled` (which keeps it focusable). */
function button(rowHtml: string): { label: string; disabled: boolean } {
  const match = /<button([^>]*)>(?:<[^>]+>)*([^<]+)/.exec(rowHtml);
  if (!match) throw new Error("no button");
  return {
    label: match[2]!,
    disabled: / (disabled=""|aria-disabled="true")/.test(match[1]!),
  };
}

beforeEach(() => {
  fixture.search = {};
});
afterEach(() => setLocale("de", { persist: false }));

describe("Sicherheit → Anmeldung", () => {
  it("titles the section and waits for the methods without rows", () => {
    const html = section();
    expect(html).toMatch(
      /<h3 id="sign-in-heading" class="settings-group-title">Anmeldung<\/h3>/,
    );
    expect(html).not.toContain("settings-action-row");
  });

  it("offers to change a password and to disconnect a connected provider", () => {
    const html = section({ password: true, providers: [CONNECTED] });
    const password = row(html, "Passwort");
    expect(password).toContain("Zum Anmelden mit deiner E-Mail-Adresse.");
    expect(button(password)).toEqual({ label: "Ändern", disabled: false });
    const google = row(html, "Google");
    expect(google).toContain(
      "Verbunden mit lena@example.test seit 10. November 2026. Trennen geht nur, solange du dich noch anders anmelden kannst.",
    );
    expect(button(google)).toEqual({ label: "Trennen", disabled: false });
  });

  it("offers to connect a provider that is not connected", () => {
    const html = section({ password: true, providers: [OPEN] });
    const google = row(html, "Google");
    expect(google).toContain("Nicht verbunden.");
    expect(button(google)).toEqual({ label: "Verbinden", disabled: false });
  });

  it("without a password, offers to set one and keeps the provider", () => {
    const html = section({ password: false, providers: [CONNECTED] });
    const password = row(html, "Passwort");
    expect(password).toContain(
      "Noch keins gesetzt. Du meldest dich mit Google an.",
    );
    expect(button(password)).toEqual({ label: "Festlegen", disabled: false });
    // The hint says why Trennen is off, and the button points to it. It
    // stays focusable (aria-disabled), so its tooltip can say it as well.
    const google = row(html, "Google");
    expect(button(google)).toEqual({ label: "Trennen", disabled: true });
    expect(google).not.toContain('disabled=""');
    const hintId = /<span id="([^"]+-hint)"/.exec(google)?.[1];
    expect(google).toMatch(new RegExp(`aria-describedby="[^"]*${hintId}"`));
  });

  it("lists a provider the operator turned off only to disconnect it", () => {
    const html = section({
      password: true,
      providers: [{ ...CONNECTED, configured: false }],
    });
    expect(button(row(html, "Google")).label).toBe("Trennen");
  });

  it("confirms a connection on the provider's row", () => {
    fixture.search = { connected: "google" };
    const google = row(
      section({ password: true, providers: [CONNECTED] }),
      "Google",
    );
    expect(google).toMatch(
      /role="status" class="ui-inline-status ui-inline-status--success">.*Google ist jetzt verbunden\./,
    );
  });

  it("opens Festlegen again after the fresh sign-in it asked for", () => {
    const methods = { password: false, providers: [CONNECTED] };
    expect(section(methods)).not.toContain(">Passwort festlegen</h2>");
    fixture.search = { set_password: 1 };
    const html = section(methods);
    expect(html).toContain(">Passwort festlegen</h2>");
    expect(html).toMatch(/for="new_password"[^>]*>Neues Passwort/);
    // Not when the sign-in failed, and not once a password is set.
    fixture.search = { set_password: 1, oidc_error: "failed" };
    expect(section(methods)).not.toContain(">Passwort festlegen</h2>");
    fixture.search = { set_password: 1 };
    expect(section({ password: true, providers: [CONNECTED] })).not.toContain(
      ">Passwort festlegen</h2>",
    );
  });

  it("shows why a connection failed on the row that started it", () => {
    fixture.search = { oidc_error: "identity_taken" };
    const html = section({ password: true, providers: [OPEN] });
    expect(row(html, "Google")).toMatch(
      /ui-inline-status--error">.*Dieses Konto beim Anbieter ist schon mit einem anderen Gelabber-Konto verbunden\./,
    );
    expect(row(html, "Passwort")).not.toContain("ui-inline-status--error");
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    const html = section({ password: false, providers: [CONNECTED] });
    expect(html).toContain(">Sign-in</h3>");
    expect(row(html, "Password")).toContain(
      "None set yet. You sign in with Google.",
    );
    expect(row(html, "Google")).toContain(
      "Connected to lena@example.test since 10 November 2026.",
    );
    expect(button(row(html, "Google")).label).toBe("Disconnect");
  });
});

describe("the dialogs of Anmeldung", () => {
  it("Ändern holds today's current and new password form", () => {
    const html = wrap(
      <ChangePasswordDialog open onClose={() => {}} onChanged={() => {}} />,
    );
    expect(html).toContain("<h2");
    expect(html).toContain(">Passwort ändern</h2>");
    expect(html).toMatch(/for="current_password"[^>]*>Aktuelles Passwort/);
    expect(html).toMatch(/for="new_password"[^>]*>Neues Passwort/);
    expect(html).toContain("Andere Geräte werden dabei abgemeldet.");
    expect(html).toMatch(
      /<button type="submit"[^>]*>Passwort ändern<\/button>/,
    );
  });

  it("Festlegen asks for the new password only", () => {
    const html = wrap(
      <SetPasswordDialog
        userId={USER}
        provider={GOOGLE}
        open
        onClose={() => {}}
        onSet={() => {}}
      />,
    );
    expect(html).toContain(">Passwort festlegen</h2>");
    expect(html).not.toContain('for="current_password"');
    expect(html).toMatch(/for="new_password"[^>]*>Neues Passwort/);
    expect(html).not.toContain("Mit Google bestätigen");
  });

  it("Festlegen offers to confirm through the provider after reauth_required", () => {
    const html = wrap(
      <SetPasswordDialog
        userId={USER}
        provider={GOOGLE}
        open
        onClose={() => {}}
        onSet={() => {}}
        initialReauth
      />,
    );
    expect(html).toContain(
      "Bestätige zuerst mit Google, dass du es bist. Danach geht dieser Dialog wieder auf und du legst das Passwort fest.",
    );
    expect(html).toMatch(/<button type="button"[^>]*>Mit Google bestätigen/);
  });

  it("Festlegen on an old sign-in asks for the fresh one before the password", () => {
    const html = wrap(
      <SetPasswordDialog
        userId={USER}
        provider={GOOGLE}
        open
        onClose={() => {}}
        onSet={() => {}}
        confirmFirst
      />,
    );
    expect(html).toContain(
      "Bestätige zuerst mit Google, dass du es bist. Danach geht dieser Dialog wieder auf und du legst das Passwort fest.",
    );
    expect(html).toMatch(/<button type="button"[^>]*>Mit Google bestätigen/);
    // Nothing to type that the way to Google would lose.
    expect(html).not.toContain('for="new_password"');
    expect(html).not.toContain('type="submit"');
    // Asked for up front, not an error.
    expect(html).not.toContain('role="alert"');
  });

  it("Verbinden asks for the current password before leaving", () => {
    const html = wrap(
      <ConnectProviderDialog provider={GOOGLE} open onClose={() => {}} />,
    );
    expect(html).toContain(">Google verbinden</h2>");
    expect(html).toContain(
      "Bestätige mit deinem Passwort. Danach geht es weiter zu Google.",
    );
    expect(html).toMatch(/for="link_current_password"[^>]*>Aktuelles Passwort/);
    expect(html).toMatch(
      /<button type="submit"[^>]*>Weiter zu Google<\/button>/,
    );
  });
});

describe("Sicherheit → Angemeldete Geräte", () => {
  // The page reads the clock: it stands at local noon on a fixed day, so the
  // calendar day words depend neither on the hour nor on the date.
  const NOW = new Date(2026, 10, 27, 12);
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"], now: NOW });
  });
  afterEach(() => {
    vi.useRealTimers();
  });
  const ago = (days: number) =>
    new Date(
      NOW.getFullYear(),
      NOW.getMonth(),
      NOW.getDate() - days,
      12,
    ).toISOString();
  const SESSIONS: DeviceSession[] = [
    {
      id: "00000000-0000-0000-0000-0000000000a1",
      client: "desktop",
      os: "linux",
      version: "0.22",
      created_at: ago(3),
      last_used_at: ago(0),
      current: true,
      new: false,
    },
    {
      id: "00000000-0000-0000-0000-0000000000a2",
      client: "firefox",
      os: "windows",
      version: "133",
      created_at: ago(20),
      last_used_at: ago(1),
      current: false,
      new: false,
    },
    {
      id: "00000000-0000-0000-0000-0000000000a3",
      client: "desktop",
      os: "windows",
      version: null,
      created_at: ago(30),
      last_used_at: ago(12),
      current: false,
      new: false,
    },
  ];
  const devices = (prepare?: (client: QueryClient) => void) =>
    wrap(<DevicesSection userId={USER} />, undefined, prepare);
  const listed = (sessions: DeviceSession[]) => (client: QueryClient) =>
    client.setQueryData(sessionsKey(USER), sessions);
  const titles = (html: string) =>
    [...html.matchAll(/class="settings-action-row__title">([^<]+)/g)].map(
      (m) => m[1],
    );

  it("lists the devices in the API's order, then Gerät anmelden and Alle anderen Geräte abmelden", () => {
    const html = devices(listed(SESSIONS));
    expect(html).toMatch(
      /<h3 id="devices" tabindex="-1"[^>]*class="settings-group-title">Angemeldete Geräte<\/h3><p class="settings-hint">Du erkennst ein Gerät nicht\? Melde es ab und ändere dein Passwort\.<\/p>/,
    );
    expect(titles(html)).toEqual([
      "Gelabber 0.22 für Linux",
      "Firefox 133 unter Windows",
      "Gelabber für Windows",
      "Gerät anmelden",
      "Alle anderen Geräte abmelden",
    ]);
  });

  it("marks this device and says when the others were last active", () => {
    const html = devices(listed(SESSIONS));
    const here = row(html, "Gelabber 0.22 für Linux");
    expect(here).toContain(
      '<span class="ui-badge ui-badge--accent">Dieses Gerät</span>',
    );
    expect(here).toContain("Zuletzt aktiv: gerade eben");
    expect(button(here)).toEqual({ label: "Abmelden", disabled: false });
    const firefox = row(html, "Firefox 133 unter Windows");
    expect(firefox).not.toContain("ui-badge");
    expect(firefox).toContain("Zuletzt aktiv: gestern");
    expect(button(firefox)).toEqual({ label: "Abmelden", disabled: false });
    expect(row(html, "Gelabber für Windows")).toContain(
      "Zuletzt aktiv: vor 12 Tagen",
    );
    expect(html.match(/class="ui-badge /g)).toHaveLength(1);
  });

  it("marks a device the account did not use before", () => {
    const html = devices(
      listed(SESSIONS.map((session, i) => ({ ...session, new: i < 2 }))),
    );
    const badges = (title: string) =>
      [...row(html, title).matchAll(/class="ui-badge [^>]*>([^<]+)/g)].map(
        (m) => m[1],
      );
    expect(badges("Gelabber 0.22 für Linux")).toEqual(["Dieses Gerät", "Neu"]);
    expect(badges("Firefox 133 unter Windows")).toEqual(["Neu"]);
    expect(badges("Gelabber für Windows")).toEqual([]);
  });

  it("names the action the same on its row and button, and keeps this device", () => {
    const others = row(
      devices(listed(SESSIONS)),
      "Alle anderen Geräte abmelden",
    );
    expect(others).toContain("Dieses Gerät bleibt angemeldet.");
    expect(others).toContain("ui-button--danger-outline");
    expect(button(others).label).toBe("Alle anderen Geräte abmelden");
  });

  it("no longer offers to sign out everywhere, this device included", () => {
    const html = devices(listed(SESSIONS));
    expect(html).not.toContain("Überall abmelden");
    expect(html).not.toContain("Auf allen Geräten abmelden");
  });

  it("offers no Alle anderen Geräte abmelden while this device is alone", () => {
    const html = devices(listed(SESSIONS.slice(0, 1)));
    expect(titles(html)).toEqual(["Gelabber 0.22 für Linux", "Gerät anmelden"]);
  });

  it("waits for the list with skeleton rows and the hint", () => {
    const html = devices();
    expect(html).toContain("ui-skeleton");
    expect(html).toContain("Du erkennst ein Gerät nicht?");
    // Signing in a new device (GEL-266) needs no list.
    expect(titles(html)).toEqual(["Gerät anmelden"]);
  });

  it("offers to load the list again when it failed", () => {
    const html = devices((client) => {
      // A server render would otherwise show the retry as loading.
      client.setDefaultOptions({ queries: { retryOnMount: false } });
      client
        .getQueryCache()
        .build(client, { queryKey: sessionsKey(USER) })
        .setState({
          status: "error",
          error: new Error("offline"),
          fetchStatus: "idle",
        });
    });
    expect(html).toMatch(
      /role="alert" class="ui-load-error"><p>Deine Geräte konnten nicht geladen werden\.<\/p>/,
    );
    expect(titles(html)).toEqual(["Gerät anmelden"]);
  });

  it("opens the sign-out dialog again after a fresh sign-in", () => {
    fixture.search = { sign_out: "others" };
    const others = devices(listed(SESSIONS));
    expect(others).toContain(">Alle anderen Geräte abmelden</h2>");
    expect(others).not.toContain("abmelden?</h2>");

    fixture.search = { sign_out: SESSIONS[2]!.id };
    const one = devices(listed(SESSIONS));
    expect(one).toContain(">Gelabber für Windows abmelden?</h2>");
    expect(one).not.toContain(">Alle anderen Geräte abmelden</h2>");
  });

  it("opens none after a failed sign-in or a stray marker", () => {
    for (const search of [
      { sign_out: "others", oidc_error: "failed" },
      { sign_out: "everything" },
      {},
    ]) {
      fixture.search = search;
      expect(devices(listed(SESSIONS))).not.toContain("</h2>");
    }
  });

  it("says on the row that the other devices are still signed in, with a retry", () => {
    const html = wrap(
      <ul>
        <OtherDevicesRow userId={USER} initialFailed />
      </ul>,
    );
    const others = row(html, "Alle anderen Geräte abmelden");
    expect(others).toContain(
      "Die anderen Geräte sind noch angemeldet. Versuche es erneut.",
    );
    expect(button(others)).toEqual({
      label: "Erneut versuchen",
      disabled: false,
    });
  });

  it("says the same on a single device's row", () => {
    const html = wrap(
      <ul>
        <OtherDeviceRow userId={USER} session={SESSIONS[1]!} initialFailed />
      </ul>,
    );
    const firefox = row(html, "Firefox 133 unter Windows");
    expect(firefox).toContain(
      "Das Gerät ist noch angemeldet. Versuche es erneut.",
    );
    expect(button(firefox).label).toBe("Erneut versuchen");
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    const html = devices(listed(SESSIONS));
    expect(html).toContain(">Signed-in devices</h3>");
    expect(html).toContain(
      "Don&#x27;t recognise a device? Sign it out and change your password.",
    );
    const here = row(html, "Gelabber 0.22 for Linux");
    expect(here).toContain(">This device</span>");
    expect(here).toContain("Last active: just now");
    expect(button(here).label).toBe("Sign out");
    expect(row(html, "Firefox 133 on Windows")).toContain(
      "Last active: yesterday",
    );
    const others = row(html, "Sign out all other devices");
    expect(others).toContain("This device stays signed in.");
    expect(button(others).label).toBe("Sign out all other devices");
  });
});

describe("the dialog that signs out other devices", () => {
  const dialog = (
    methods: Methods,
    target: { id: string } | "others",
    initialReauth = false,
  ) =>
    wrap(
      <SignOutDialog
        userId={USER}
        target={target}
        title={
          target === "others"
            ? "Alle anderen Geräte abmelden"
            : "Firefox 133 unter Windows abmelden?"
        }
        lead={target === "others" ? "Dieses Gerät bleibt angemeldet." : null}
        submitLabel={
          target === "others" ? "Alle anderen Geräte abmelden" : "Abmelden"
        }
        open
        onClose={() => {}}
        onFailed={() => {}}
        initialReauth={initialReauth}
      />,
      methods,
    );

  it("asks for the current password before signing out the others", () => {
    const html = dialog({ password: true, providers: [] }, "others");
    expect(html).toContain(">Alle anderen Geräte abmelden</h2>");
    expect(html).toContain("Dieses Gerät bleibt angemeldet.");
    expect(html).toMatch(
      /for="sign_out_current_password"[^>]*>Aktuelles Passwort/,
    );
    expect(html).toMatch(
      /autoComplete="current-password"|autocomplete="current-password"/,
    );
    expect(html).toContain("Bestätige mit deinem Passwort.");
    expect(html).toMatch(/<button type="button"[^>]*>Abbrechen<\/button>/);
    expect(html).toMatch(
      /<button type="submit" class="ui-button ui-button--danger[^"]*"[^>]*>Alle anderen Geräte abmelden<\/button>/,
    );
  });

  it("asks for it before signing out a single device too", () => {
    const html = dialog({ password: true, providers: [] }, { id: "a2" });
    expect(html).toContain(">Firefox 133 unter Windows abmelden?</h2>");
    expect(html).toMatch(
      /for="sign_out_current_password"[^>]*>Aktuelles Passwort/,
    );
  });

  it("asks an account without a password for nothing to type", () => {
    const html = dialog({ password: false, providers: [CONNECTED] }, "others");
    expect(html).not.toContain('for="sign_out_current_password"');
    expect(html).not.toContain("Mit Google bestätigen");
  });

  it("offers a fresh sign-in through the provider after reauth_required", () => {
    const html = dialog(
      { password: false, providers: [CONNECTED] },
      "others",
      true,
    );
    expect(html).toContain(
      "Bitte bestätige zuerst, dass du es bist, und melde dich noch einmal an.",
    );
    expect(html).toMatch(/<button type="button"[^>]*>Mit Google bestätigen/);
  });
});

describe("Sicherheit → Kontodaten", () => {
  const data = (status?: ExportStatus) =>
    wrap(<AccountDataSection userId={USER} />, undefined, (client) => {
      if (status) client.setQueryData(exportKey(USER), status);
    });
  const exportRowOf = (html: string) => row(html, "Daten exportieren");
  const NONE: ExportStatus = {
    export: null,
    mail: true,
    max_bytes: 10 * 1024 ** 3,
  };
  const exported = (extra: Partial<ExportView>): ExportStatus => ({
    ...NONE,
    export: {
      state: "ready",
      requested_at: "2026-11-10T18:00:00Z",
      finished_at: "2026-11-10T18:05:00Z",
      expires_at: "2026-11-17T12:00:00Z",
      size_bytes: 2_621_440,
      options: EVERYTHING,
      failure: null,
      can_request_at: "2026-11-11T18:00:00Z",
      ...extra,
    },
  });

  it("titles the section, the export first, then deactivating and deleting", () => {
    const html = data(NONE);
    expect(html).toMatch(
      /<h3 id="account-data-heading" class="settings-group-title">Kontodaten<\/h3>/,
    );
    const titles = [
      ...html.matchAll(/class="settings-action-row__title">([^<]+)/g),
    ].map((m) => m[1]);
    expect(titles).toEqual([
      "Daten exportieren",
      "Konto deaktivieren",
      "Konto löschen",
    ]);
    const deactivate = row(html, "Konto deaktivieren");
    expect(deactivate).toContain(
      "Verbirgt dein Konto, bis du dich wieder anmeldest. Nachrichten und Mitgliedschaften bleiben.",
    );
    // Reversible, so not as loud as deleting.
    expect(deactivate).not.toContain("ui-button--danger");
    expect(button(deactivate)).toEqual({
      label: "Konto deaktivieren",
      disabled: false,
    });
    const remove = row(html, "Konto löschen");
    expect(remove).toContain(
      "Endgültig. Server, die dir gehören, übergibst oder löschst du vorher.",
    );
    expect(remove).toContain("ui-button--danger-outline");
    expect(button(remove)).toEqual({ label: "Konto löschen", disabled: false });
  });

  it("opens Konto löschen again after Mit Google bestätigen", () => {
    expect(data(NONE)).not.toContain("Konto endgültig löschen?");
    fixture.search = { delete: 1 };
    expect(data(NONE)).toContain("Konto endgültig löschen?");
    fixture.search = { delete: 1, oidc_error: "failed" };
    expect(data(NONE)).not.toContain("Konto endgültig löschen?");
  });

  it("opens Konto deaktivieren again after Mit Google bestätigen, and only it", () => {
    fixture.search = { deactivate: 1 };
    const html = data(NONE);
    expect(html).toContain("Konto deaktivieren?");
    expect(html).not.toContain("Konto endgültig löschen?");
  });

  it("offers a first export", () => {
    const html = exportRowOf(data(NONE));
    expect(html).toContain(
      "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du bekommst eine E-Mail, sobald es bereitsteht.",
    );
    expect(button(html)).toEqual({
      label: "Export anfordern",
      disabled: false,
    });
  });

  it("disables the button while the archive is built", () => {
    const html = exportRowOf(
      data({ ...exported({ state: "running" }), mail: false }),
    );
    expect(html).toContain("Wird erstellt. Das kann eine Weile dauern.");
    expect(button(html)).toEqual({ label: "Wird erstellt…", disabled: true });
    // Focusable, so the button that asked keeps focus once it reads this.
    expect(html).not.toMatch(/<button[^>]* disabled=""/);
  });

  it("links the ready archive as the primary action, alone within a day", () => {
    const html = exportRowOf(
      data(exported({ can_request_at: "2126-11-11T18:00:00Z" })),
    );
    expect(html).toContain("Bereit bis 17. November 2026, 2,5 MB.");
    expect(html).toContain("Einen neuen Export kannst du ab");
    expect(html).toMatch(
      /<a href="\/api\/me\/export\/download" class="ui-button ui-button--primary ui-button--sm"[^>]*>Herunterladen<\/a>/,
    );
    expect(html).not.toContain("Neuer Export");
  });

  it("offers a new export beside the download after a day", () => {
    const html = exportRowOf(
      data(exported({ can_request_at: "2025-11-11T18:00:00Z" })),
    );
    expect(button(html)).toEqual({ label: "Neuer Export", disabled: false });
    expect(html).toContain(">Herunterladen</a>");
    expect(html).not.toContain("Einen neuen Export kannst du ab");
  });

  it("says why the export failed and offers to ask again", () => {
    const html = exportRowOf(
      data(exported({ state: "failed", failure: "too_large" })),
    );
    expect(html).toContain(
      "Das Archiv wäre größer als 10 GB. Lass deine Dateien weg und versuche es erneut.",
    );
    expect(button(html).label).toBe("Erneut anfordern");
  });

  it("waits for the export state, Konto löschen ready", () => {
    const html = data();
    expect(html).toContain("ui-skeleton");
    expect(html).not.toContain(">Daten exportieren<");
    expect(button(row(html, "Konto löschen")).label).toBe("Konto löschen");
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    const html = data({ ...NONE, mail: false });
    expect(html).toContain(">Account data</h3>");
    const exported = row(html, "Export data");
    expect(exported).toContain(
      "Your messages, files and account data as an archive. You can download it here as soon as it is ready.",
    );
    expect(button(exported).label).toBe("Request export");
    expect(button(row(html, "Delete account")).label).toBe("Delete account");
    expect(row(html, "Deactivate account")).toContain(
      "Hides your account until you sign in again. Messages and memberships stay.",
    );
  });
});

describe("the dialog Konto löschen", () => {
  const SERVER_ID = "00000000-0000-0000-0000-0000000000b1";

  const dialog = (
    methods: Methods,
    prepare?: (client: QueryClient) => void,
    initialOwned?: { id: string; name: string; member_count?: number }[],
  ) =>
    wrap(
      <LeaveAccountDialog
        userId={USER}
        end="deleted"
        open
        onClose={() => {}}
        initialOwned={initialOwned ?? null}
      />,
      methods,
      prepare,
    );

  it("asks for the password when no server is in the way", () => {
    const html = dialog({ password: true, providers: [] });
    expect(html).toContain(">Konto endgültig löschen?</h2>");
    expect(html).toContain(
      "Wenn dein Konto gelöscht ist, verlässt du alle Server, und deine Freundschaften, Dateien und Reaktionen werden entfernt. Deine Nachrichten bleiben ohne deinen Namen oder werden gelöscht, je nachdem, was du unten wählst. Wer mit dir Direktnachrichten geschrieben hat, behält seine eigenen Nachrichten.",
    );
    expect(html).toContain(
      "Exportiere deine Daten vorher, wenn du sie behalten willst.",
    );
    expect(html).toMatch(/for="delete_password"[^>]*>Passwort/);
    expect(html).toMatch(
      /autoComplete="current-password"|autocomplete="current-password"/,
    );
    expect(html).toMatch(/<button type="button"[^>]*>Abbrechen<\/button>/);
    expect(html).toMatch(
      /<button type="submit" class="ui-button ui-button--danger[^"]*"[^>]*>Konto löschen<\/button>/,
    );
  });

  it("asks an account without a password for its address", () => {
    const html = dialog({ password: false, providers: [CONNECTED] });
    expect(html).not.toContain('for="delete_password"');
    expect(html).toMatch(/for="delete_email"[^>]*>E-Mail-Adresse/);
    expect(html).toContain('type="email"');
    expect(html).toContain(
      "Dein Konto hat kein Passwort. Gib zur Bestätigung seine E-Mail-Adresse ein.",
    );
  });

  it("offers a fresh sign-in through the provider after reauth_required", () => {
    const html = wrap(
      <LeaveAccountDialog
        userId={USER}
        end="deleted"
        open
        onClose={() => {}}
        initialReauth
      />,
      { password: false, providers: [CONNECTED] },
    );
    expect(html).toContain(
      "Bestätige zuerst mit Google, dass du es bist. Danach geht dieser Dialog wieder auf.",
    );
    expect(html).toMatch(/<button type="button"[^>]*>Mit Google bestätigen/);
  });

  it("on an old sign-in asks for the fresh one before the address", () => {
    const html = wrap(
      <LeaveAccountDialog
        userId={USER}
        end="deleted"
        open
        onClose={() => {}}
        confirmFirst
      />,
      { password: false, providers: [CONNECTED] },
    );
    expect(html).toContain(
      "Bestätige zuerst mit Google, dass du es bist. Danach geht dieser Dialog wieder auf.",
    );
    expect(html).toMatch(/<button type="button"[^>]*>Mit Google bestätigen/);
    expect(html).not.toContain('for="delete_email"');
    expect(html).not.toContain('type="submit"');
    // An account with a password confirms with it, however old the sign-in.
    const withPassword = wrap(
      <LeaveAccountDialog
        userId={USER}
        end="deleted"
        open
        onClose={() => {}}
        confirmFirst
      />,
      { password: true, providers: [CONNECTED] },
    );
    expect(withPassword).toMatch(/for="delete_password"[^>]*>Passwort/);
    expect(withPassword).not.toContain("Mit Google bestätigen");
  });

  it("states until when the account is only deactivated (GEL-291)", () => {
    const html = dialog({ password: true, providers: [] }, (client) =>
      client.setQueryData(deletionTermsKey(USER), {
        grace_days: 14,
        due_at: "2027-01-01T12:00:00Z",
      }),
    );
    expect(html).toContain(
      "14 Tage lang, bis zum 1. Januar 2027, ist dein Konto nur deaktiviert und alles bleibt erhalten. Meldest du dich vorher an, stellst du es wieder her.",
    );
    expect(html).not.toContain("sofort gelöscht");
  });

  it("says when the deletion is carried out at once", () => {
    const html = dialog({ password: true, providers: [] }, (client) =>
      client.setQueryData(deletionTermsKey(USER), {
        grace_days: 0,
        due_at: null,
      }),
    );
    expect(html).toContain(
      "Dein Konto wird sofort gelöscht. Das lässt sich nicht rückgängig machen.",
    );
    expect(html).not.toContain("nur deaktiviert");
  });

  it("keeps the messages for others unless they are deleted too", () => {
    const html = dialog({ password: true, providers: [] });
    expect(html).toContain(
      '<legend class="ui-label mb-2">Deine Nachrichten</legend>',
    );
    const choices = [
      ...html.matchAll(
        /<input type="radio"[^>]*?( checked="")?\/><span class="ui-choice-text">([^<]+)/g,
      ),
    ].map((match) => [match[2], Boolean(match[1])]);
    expect(choices).toEqual([
      ["Meine Nachrichten für andere behalten, ohne meinen Namen", true],
      ["Meine Nachrichten auch löschen", false],
    ]);
  });

  it("lists the servers in the way, each to hand over or delete", () => {
    // As from the server list, which has no member count.
    const html = dialog({ password: true, providers: [] }, undefined, [
      { id: SERVER_ID, name: "Wohnzimmer" },
    ]);
    expect(html).toContain(">Konto löschen</h2>");
    expect(html).toContain(
      "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto löschst.",
    );
    const owned = row(html, "Wohnzimmer");
    expect(owned).not.toContain("Mitglied");
    expect(owned).toMatch(/<button[^>]*>Übergeben…<\/button>/);
    expect(owned).toMatch(
      /<button[^>]*ui-button--danger-outline[^>]*>Server löschen<\/button>/,
    );
    expect(html).not.toContain('for="delete_password"');
    expect(html).toMatch(/<button type="button"[^>]*>Schließen<\/button>/);
  });

  it("shows the servers of a 409 owns_servers the same way", () => {
    const html = dialog({ password: true, providers: [] }, undefined, [
      { id: "s9", name: "Werkstatt", member_count: 1 },
    ]);
    expect(html).toContain(">Konto löschen</h2>");
    expect(row(html, "Werkstatt")).toContain("1 Mitglied");
  });
});

describe("the dialog Konto deaktivieren (GEL-287)", () => {
  const dialog = (
    methods: Methods,
    initialOwned?: { id: string; name: string; member_count?: number }[],
  ) =>
    wrap(
      <LeaveAccountDialog
        userId={USER}
        end="deactivated"
        open
        onClose={() => {}}
        initialOwned={initialOwned ?? null}
      />,
      methods,
    );

  it("asks for the password and says what stays", () => {
    const html = dialog({ password: true, providers: [] });
    expect(html).toContain(">Konto deaktivieren?</h2>");
    expect(html).toContain(
      "Du wirst überall abgemeldet. Niemand kann dir schreiben oder dir eine Freundschaftsanfrage senden. Deine Nachrichten, Dateien und Mitgliedschaften bleiben. Melde dich wieder an, um dein Konto wiederherzustellen.",
    );
    // Nothing is deleted, so no export is suggested, and nothing is asked
    // about the messages (GEL-291).
    expect(html).not.toContain("Exportiere deine Daten vorher");
    expect(html).not.toContain("Deine Nachrichten</legend>");
    expect(html).toMatch(/for="delete_password"[^>]*>Passwort/);
    expect(html).toMatch(/<button type="button"[^>]*>Abbrechen<\/button>/);
    expect(html).toMatch(
      /<button type="submit" class="ui-button ui-button--danger[^"]*"[^>]*>Deaktivieren<\/button>/,
    );
  });

  it("asks an account without a password for its address", () => {
    const html = dialog({ password: false, providers: [CONNECTED] });
    expect(html).not.toContain('for="delete_password"');
    expect(html).toMatch(/for="delete_email"[^>]*>E-Mail-Adresse/);
    expect(html).toContain(
      "Dein Konto hat kein Passwort. Gib zur Bestätigung seine E-Mail-Adresse ein.",
    );
  });

  it("lists the servers in the way with its own lead", () => {
    const html = dialog({ password: true, providers: [] }, [
      { id: "s9", name: "Werkstatt", member_count: 3 },
    ]);
    expect(html).toContain(">Konto deaktivieren</h2>");
    expect(html).toContain(
      "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto deaktivierst.",
    );
    expect(row(html, "Werkstatt")).toContain("3 Mitglieder");
    expect(html).not.toContain('for="delete_password"');
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    const html = dialog({ password: true, providers: [] });
    expect(html).toContain(">Deactivate your account?</h2>");
    expect(html).toMatch(/<button type="submit"[^>]*>Deactivate<\/button>/);
  });
});
