import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { PublicPages } from "../public/pages.ts";

const fixture = vi.hoisted(() => ({
  search: {} as Record<string, unknown>,
  mail: undefined as boolean | undefined,
  links: [] as string[],
  registration: undefined as "open" | "invitation" | undefined,
  minAge: null as number | null,
  providers: [] as { id: string; name: string }[],
  desktop: null as "windows" | "linux" | null,
}));

vi.mock("@tanstack/react-router", () => ({
  useSearch: () => fixture.search,
  useNavigate: () => () => Promise.resolve(),
  Link: ({
    children,
    to,
    search,
    className,
  }: {
    children: ReactNode;
    to: string;
    search?: Record<string, string>;
    className?: string;
  }) => {
    fixture.links.push(to);
    return (
      <a
        href={`${to}${search && Object.keys(search).length ? `?${new URLSearchParams(search)}` : ""}`}
        className={className}
      >
        {children}
      </a>
    );
  },
}));
// A server render reads a store's first state: the system comes from here.
vi.mock("../pwa/install.ts", async (importOriginal) => {
  const real = await importOriginal<typeof import("../pwa/install.ts")>();
  type State = ReturnType<typeof real.useInstallation.getState>;
  return {
    ...real,
    useInstallation: <T,>(select?: (state: State) => T) => {
      const state = {
        ...real.useInstallation.getInitialState(),
        desktop: fixture.desktop,
      };
      return select ? select(state) : state;
    },
  };
});
vi.mock("../auth/mail.ts", () => ({
  useAccountMailStatus: () => fixture.mail,
}));
vi.mock("../auth/providers.ts", () => ({
  useAuthProviders: () => fixture.providers,
  usePasskeySignIn: () => false,
}));
vi.mock("../auth/registration.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/registration.ts")>()),
  useRegistrationMode: () => fixture.registration,
  useMinAge: () => fixture.minAge,
}));

import { AuthFrame } from "./AuthLayout.tsx";
import { ApiError } from "../api/client.ts";
import {
  confirmationHelpReason,
  sendConfirmationLink,
} from "../auth/confirmationHelp.ts";
import { ConfirmationHelp } from "./ConfirmationHelp.tsx";
import { LoginPage } from "./LoginPage.tsx";
import { MailSent, RegisterPage } from "./RegisterPage.tsx";

function render(page: ReactNode, publicPages?: PublicPages): string {
  const client = new QueryClient();
  if (publicPages)
    client.setQueryData(["instance", "public-pages"], publicPages);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>{page}</QueryClientProvider>,
  );
}

const INVITE_BANNER = "Einladung erhalten.";

beforeEach(() => {
  fixture.search = {};
  fixture.mail = undefined;
  fixture.links = [];
  fixture.registration = undefined;
  fixture.minAge = null;
  fixture.providers = [];
  fixture.desktop = null;
});

describe("login page", () => {
  it("tells an invitee what is going on and offers an account first", () => {
    fixture.search = { redirect: "/invite/k7xm2pqrstuv" };
    const html = render(<LoginPage />);
    expect(html).toContain(INVITE_BANNER);
    expect(html).toMatch(
      /<a href="\/register\?redirect=%2Finvite%2Fk7xm2pqrstuv" class="ui-button ui-button--secondary ui-button--lg[^"]*">Konto anlegen<\/a>/,
    );
    expect(html.indexOf("Konto anlegen")).toBeLessThan(html.indexOf("<form"));
    expect(html).not.toContain("Noch kein Konto?");
  });

  it("keeps the plain sign-in for everyone else", () => {
    const html = render(<LoginPage />);
    expect(html).not.toContain(INVITE_BANNER);
    expect(html).toContain("Noch kein Konto?");
    expect(html).not.toContain('role="alert"');
    expect(html).not.toContain('role="status"');
  });

  it("says why the session ended, without an alert", () => {
    fixture.search = { reason: "expired", redirect: "/s/1" };
    const html = render(<LoginPage />);
    expect(html).toContain(
      '<p role="status" class="auth-banner">Sitzung abgelaufen. Melde dich erneut an.</p>',
    );
    expect(html).not.toContain(INVITE_BANNER);
  });

  it("says until when a deleted account can be restored, in the same place (GEL-291)", () => {
    fixture.search = { reason: "deleted", until: "2027-01-01T12:00:00Z" };
    const html = render(<LoginPage />);
    expect(html).toContain(
      '<p role="status" class="auth-banner">Dein Konto wird am 1. Januar 2027 gelöscht. Melde dich vorher an, um es wiederherzustellen.</p>',
    );
    expect(html).not.toContain("Sitzung abgelaufen");
  });

  it("without the date, says the deletion may still wait", () => {
    fixture.search = { reason: "deleted" };
    expect(render(<LoginPage />)).toContain(
      '<p role="status" class="auth-banner">Dein Konto wird gelöscht. Solange die Frist läuft, stellst du es wieder her, indem du dich anmeldest.</p>',
    );
  });

  it("tells a routine expiry from a security event (GEL-83)", () => {
    const banner = (reason: string) => {
      fixture.search = { reason };
      const html = render(<LoginPage />);
      return /<p role="status" class="auth-banner">([^<]*)<\/p>/.exec(
        html,
      )?.[1];
    };
    expect(banner("signed_out")).toBe(
      "Du wurdest auf einem anderen Gerät abgemeldet. Melde dich erneut an.",
    );
    expect(banner("password_changed")).toBe(
      "Dein Passwort wurde geändert. Melde dich mit dem neuen Passwort an.",
    );
    expect(banner("disabled")).toBe("Dein Konto wurde vom Betreiber gesperrt.");
    expect(banner("expired")).toBe("Sitzung abgelaufen. Melde dich erneut an.");
  });

  it("offers a way back into a forgotten password, mail or not", () => {
    expect(render(<LoginPage />)).toContain('<p class="auth-recovery"></p>');
    fixture.mail = false;
    expect(render(<LoginPage />)).toContain(
      "Passwort vergessen? Frag die Person, die diesen Gelabber-Server betreibt.",
    );
    fixture.mail = true;
    expect(render(<LoginPage />)).toContain(
      '<a href="/forgot-password" class="auth-link">Passwort vergessen?</a>',
    );
  });

  it("lets the password be shown", () => {
    const html = render(<LoginPage />);
    expect(html).toMatch(/aria-label="Passwort anzeigen" aria-pressed="false"/);
  });
});

describe("signing in with another device (GEL-266)", () => {
  it("is offered under the form, whatever else the instance offers", () => {
    const html = render(<LoginPage />);
    const offer = html.indexOf("Mit anderem Gerät anmelden</button>");
    expect(offer).toBeGreaterThan(html.indexOf("</form>"));
  });

  it("says why to sign in when the way leads on to approving a device", () => {
    fixture.search = { redirect: "/settings/security#device=ABCD2345" };
    expect(render(<LoginPage />)).toContain(
      '<p role="status" class="auth-banner">Melde dich hier an. Danach kannst du das andere Gerät anmelden.</p>',
    );
    fixture.search = { redirect: "/settings/security" };
    expect(render(<LoginPage />)).not.toContain("das andere Gerät");
  });
});

describe("the desktop app on the sign-in page (GEL-274)", () => {
  const SERVER = "https://gelabber.example";
  beforeEach(() => vi.stubGlobal("window", { location: { origin: SERVER } }));
  afterEach(() => vi.unstubAllGlobals());

  it("offers it on Windows and Linux, with this server's address", () => {
    for (const [desktop, name] of [
      ["windows", "Windows"],
      ["linux", "Linux"],
    ] as const) {
      fixture.desktop = desktop;
      const html = render(<LoginPage />);
      expect(html).toContain(`<summary>Desktop-App für ${name}`);
      expect(html).toContain(`<code>${SERVER}</code>`);
    }
  });

  it("says nothing of it elsewhere", () => {
    expect(render(<LoginPage />)).not.toContain("Desktop-App");
  });
});

describe("register page", () => {
  it("shows the invite banner and keeps the invite on the way to sign-in", () => {
    fixture.search = { redirect: "/invite/k7xm2pqrstuv" };
    const html = render(<RegisterPage />);
    expect(html).toContain(INVITE_BANNER);
    expect(html).toContain(
      '<a href="/login?redirect=%2Finvite%2Fk7xm2pqrstuv" class="auth-link">Anmelden</a>',
    );
    expect(html).toMatch(/aria-label="Passwort anzeigen"/);
  });

  it("is a plain form without an invite", () => {
    const html = render(<RegisterPage />);
    expect(html).not.toContain(INVITE_BANNER);
    expect(html).not.toContain('role="alert"');
  });
});

describe("what a new account accepts (GEL-251)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  const pages = (
    legal: PublicPages["legal"] = {
      terms: { de: "/de/nutzungsbedingungen", en: "/en/terms" },
      privacy: { de: "/de/datenschutz", en: "/en/privacy" },
    },
  ): PublicPages => ({ landing: false, legal });
  const link = (href: string, text: string) =>
    `<a href="${href}" target="_blank" rel="noopener noreferrer" class="auth-link">${text}</a>`;

  it("names the published terms and privacy policy with links", () => {
    const html = render(<RegisterPage />, pages());
    expect(html).toContain(
      "Wenn du ein Konto anlegst, akzeptierst du die " +
        link("/de/nutzungsbedingungen", "Nutzungsbedingungen") +
        " und die " +
        link("/de/datenschutz", "Datenschutzerklärung"),
    );
    setLocale("en", { persist: false });
    expect(render(<RegisterPage />, pages())).toContain(
      "By creating an account you accept the " +
        link("/en/terms", "Terms") +
        " and the " +
        link("/en/privacy", "Privacy policy"),
    );
  });

  it("names only what is published, and nothing without either", () => {
    const terms = render(
      <RegisterPage />,
      pages({ terms: { de: "/de/nutzungsbedingungen" } }),
    );
    expect(terms).toContain(
      "akzeptierst du die " +
        link("/de/nutzungsbedingungen", "Nutzungsbedingungen") +
        "</p>",
    );
    const privacy = render(
      <RegisterPage />,
      pages({ privacy: { en: "/en/privacy" } }),
    );
    expect(privacy).toContain(
      "akzeptierst du die " +
        link("/en/privacy", "Datenschutzerklärung") +
        "</p>",
    );
    const imprintOnly = render(
      <RegisterPage />,
      pages({ imprint: { de: "/de/impressum" } }),
    );
    expect(imprintOnly).not.toContain("akzeptierst");
    expect(render(<RegisterPage />)).not.toContain("akzeptierst");
  });

  it("asks to confirm the minimum age only when the instance has one", () => {
    expect(render(<RegisterPage />)).not.toContain('id="age_confirmed"');
    fixture.minAge = 16;
    const html = render(<RegisterPage />);
    expect(html).toMatch(
      /<input type="checkbox" class="ui-check" id="age_confirmed"[^>]*\/><span class="ui-choice-text">Ich bin mindestens 16 Jahre alt<\/span>/,
    );
    expect(html).not.toMatch(/id="age_confirmed"[^>]*checked/);
    expect(html).not.toContain("Geburt");
  });
});

describe("register page on an invitation-only instance", () => {
  const FIELD = /<label[^>]*for="invitation"[^>]*>Einladungscode<\/label>/;
  const ONLY =
    '<p role="status" class="auth-banner">Gelabber ist gerade nur mit Einladung offen.</p>';

  it("asks for a code and says why", () => {
    fixture.registration = "invitation";
    const html = render(<RegisterPage />);
    expect(html).toMatch(FIELD);
    expect(html).toContain(ONLY);
    expect(html).toMatch(/<input[^>]*id="invitation"[^>]*value=""/);
    // The code field comes after the password, before the submit button.
    expect(html.indexOf('id="invitation"')).toBeGreaterThan(
      html.indexOf('id="password"'),
    );
  });

  it("pre-fills the field from the link, open instance or not", () => {
    for (const mode of ["open", "invitation", undefined] as const) {
      fixture.registration = mode;
      fixture.search = { invitation: "k7m2p9qrs4tx" };
      const html = render(<RegisterPage />);
      expect(html).toMatch(FIELD);
      expect(html).toMatch(
        /<input[^>]*id="invitation"[^>]*value="k7m2p9qrs4tx"/,
      );
      expect(html).not.toContain(ONLY);
    }
  });

  it("lets a server invite admit without a code field", () => {
    fixture.registration = "invitation";
    fixture.search = { redirect: "/invite/k7xm2pqrstuv" };
    const html = render(<RegisterPage />);
    expect(html).toContain(INVITE_BANNER);
    expect(html).not.toMatch(FIELD);
    expect(html).not.toContain(ONLY);
  });

  it("shows no field on an open instance or before the mode is known", () => {
    for (const mode of ["open", undefined] as const) {
      fixture.registration = mode;
      const html = render(<RegisterPage />);
      expect(html).not.toContain('id="invitation"');
      expect(html).not.toContain("nur mit Einladung");
    }
  });

  it("says why a sign-in was refused, with the code field", () => {
    fixture.search = { oidc_error: "invitation_required" };
    let html = render(<RegisterPage />);
    expect(html).toContain(
      '<p role="status" class="ui-form-error">Zum Registrieren brauchst du eine Einladung.</p>',
    );
    expect(html).toMatch(FIELD);
    fixture.registration = "invitation";
    fixture.search = { oidc_error: "invitation_invalid", invitation: "abc" };
    html = render(<RegisterPage />);
    expect(html).toContain(
      '<p role="status" class="ui-form-error">Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.</p>',
    );
    expect(html).not.toContain(ONLY);
    expect(html).toMatch(/<input[^>]*id="invitation"[^>]*value="abc"/);
  });

  it("speaks English too", () => {
    setLocale("en", { persist: false });
    try {
      fixture.registration = "invitation";
      const html = render(<RegisterPage />);
      expect(html).toMatch(/>Invitation code<\/label>/);
      expect(html).toContain("Gelabber is open by invitation only for now.");
      fixture.search = { oidc_error: "invitation_invalid" };
      expect(render(<RegisterPage />)).toContain(
        "This invitation is unknown, expired or already used.",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });
});

describe("mail sent", () => {
  const props = {
    email: "neu@example.org",
    password: "secret-secret",
    onOtherAddress: () => {},
  };

  it("takes focus on its heading and says where the link leads", () => {
    const html = render(
      <MailSent {...props} redirect="/invite/k7xm2pqrstuv" />,
    );
    expect(html).toContain('<h1 tabindex="-1">Postfach prüfen</h1>');
    expect(html).toContain("Danach geht es weiter zur Einladung.");
    expect(render(<MailSent {...props} redirect={undefined} />)).not.toContain(
      "zur Einladung",
    );
  });

  it("waits a minute before it sends the link again", () => {
    const html = render(<MailSent {...props} redirect={undefined} />);
    expect(html).toMatch(
      /<button[^>]*disabled=""[^>]*>Erneut senden \(60 s\)<\/button>/,
    );
    expect(html).toContain(">Andere Adresse verwenden</button>");
    expect(html).toContain('role="status"');
  });

  it("offers to go on once the address is confirmed (GEL-243)", () => {
    const html = render(<MailSent {...props} redirect={undefined} />);
    expect(html).toMatch(
      /<button type="button"[^>]*>Ich habe bestätigt<\/button>/,
    );
    setLocale("en", { persist: false });
    try {
      expect(render(<MailSent {...props} redirect={undefined} />)).toMatch(
        /<button type="button"[^>]*>I’ve confirmed it<\/button>/,
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });
});

describe("in English", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("signs in and registers in English", () => {
    setLocale("en", { persist: false });
    fixture.mail = false;
    const login = render(<LoginPage />);
    expect(login).toContain("<h1>Sign in</h1>");
    expect(login).toContain("No account yet?");
    expect(login).toContain("Ask the person who runs this Gelabber server.");
    expect(login).not.toContain("Anmelden");
    const register = render(<RegisterPage />);
    expect(register).toContain("<h1>Create account</h1>");
    expect(register).toContain("At least 8 characters.");
  });

  it("names the address in bold in the mail-sent text", () => {
    setLocale("en", { persist: false });
    const html = render(
      <MailSent
        email="new@example.org"
        password="secret-secret"
        redirect={undefined}
        onOtherAddress={() => {}}
      />,
    );
    expect(html).toContain(
      "Confirmation link sent to <strong>new@example.org</strong>. It is valid for 24 hours.",
    );
    expect(html).toMatch(/>Send again \(60 s\)<\/button>/);
  });
});

describe("legal links under the card", () => {
  afterEach(() => setLocale("de", { persist: false }));

  const ALL: PublicPages = {
    landing: false,
    legal: {
      terms: { de: "/de/nutzungsbedingungen", en: "/en/terms" },
      imprint: { de: "/de/impressum", en: "/en/imprint" },
      privacy: { de: "/de/datenschutz", en: "/en/privacy" },
    },
  };
  const frame = (pages?: PublicPages) =>
    render(
      <AuthFrame>
        <section className="lr-auth-card">Karte</section>
      </AuthFrame>,
      pages,
    );

  it("lists the published pages after the card, in the reference's order", () => {
    const html = frame(ALL);
    expect(html).toContain(
      '<section class="lr-auth-card">Karte</section><div class="auth-meta"><nav class="auth-legal" aria-label="Rechtliches">' +
        '<a href="/de/impressum">Impressum</a>' +
        '<a href="/de/datenschutz">Datenschutz</a>' +
        '<a href="/de/nutzungsbedingungen">Nutzungsbedingungen</a></nav>',
    );
  });

  // Before sign-in the language setting is out of reach (GEL-246).
  const SWITCH =
    '<div role="group" class="auth-language" aria-label="Sprache">' +
    '<span><button type="button" lang="de" aria-pressed="true">Deutsch</button></span>' +
    '<span><span aria-hidden="true">·</span><button type="button" lang="en" aria-pressed="false">English</button></span>' +
    "</div></div></div></main>";

  it("offers Deutsch · English after the legal links", () => {
    expect(frame(ALL)).toContain(
      '<a href="/de/nutzungsbedingungen">Nutzungsbedingungen</a></nav>' +
        SWITCH,
    );
  });

  it("offers the switch without a published page too", () => {
    expect(frame()).toContain(
      '<section class="lr-auth-card">Karte</section><div class="auth-meta">' +
        SWITCH,
    );
  });

  it("names each language in its own and marks the shown one", () => {
    setLocale("en", { persist: false });
    const html = frame();
    expect(html).toContain('aria-label="Language"');
    expect(html).toContain(
      '<button type="button" lang="de" aria-pressed="false">Deutsch</button>',
    );
    expect(html).toContain(
      '<button type="button" lang="en" aria-pressed="true">English</button>',
    );
  });

  it("names and links them in the UI language", () => {
    setLocale("en", { persist: false });
    const html = frame(ALL);
    expect(html).toContain(
      '<nav class="auth-legal" aria-label="Legal">' +
        '<a href="/en/imprint">Imprint</a>' +
        '<a href="/en/privacy">Privacy</a>' +
        '<a href="/en/terms">Terms</a></nav>',
    );
  });

  it("shows exactly the published pages", () => {
    const html = frame({
      landing: false,
      legal: { privacy: { de: "/de/datenschutz" } },
    });
    expect(html).toContain(
      '<nav class="auth-legal" aria-label="Rechtliches"><a href="/de/datenschutz">Datenschutz</a></nav>',
    );
    setLocale("en", { persist: false });
    expect(
      frame({ landing: false, legal: { privacy: { de: "/de/datenschutz" } } }),
    ).toContain('<a href="/de/datenschutz">Privacy</a>');
  });

  it("draws no row without a published page", () => {
    expect(frame()).not.toContain("<nav");
    expect(frame({ landing: true, legal: {} })).not.toContain("<nav");
  });

  it("makes the brand a plain link only while the landing page is on", () => {
    // The mocked router Link draws the same anchor, and notes where it led.
    const brand = '<a href="/" class="auth-brand">';
    expect(frame(ALL)).toContain(brand);
    expect(fixture.links).toEqual(["/"]);
    fixture.links = [];
    expect(frame({ ...ALL, landing: true })).toContain(brand);
    expect(fixture.links).toEqual([]);
  });
});

describe("sign-in through a provider", () => {
  const GOOGLE = { id: "google", name: "Google" };
  const button = (label: string) =>
    new RegExp(
      `<button type="button" class="ui-button ui-button--secondary ui-button--lg auth-provider auth-provider--google auth-provider--light"><svg class="auth-provider__logo" viewBox="0 0 48 48" width="20" height="20" aria-hidden="true" focusable="false">(<path fill="#[0-9A-F]{6}" d="[^"]+"></path>){4}</svg>${label}</button>`,
    );
  const DIVIDER = '<p class="auth-divider">oder</p>';

  afterEach(() => setLocale("de", { persist: false }));

  it("shows nothing new while no provider is configured", () => {
    for (const page of [<LoginPage />, <RegisterPage />]) {
      const html = render(page);
      expect(html).not.toContain("auth-provider");
      expect(html).not.toContain(DIVIDER);
    }
  });

  it("puts a button per provider and the divider above the form", () => {
    fixture.providers = [GOOGLE];
    for (const page of [<LoginPage />, <RegisterPage />]) {
      const html = render(page);
      expect(html).toMatch(button("Über Google (anmelden|registrieren)"));
      expect(html).toContain(DIVIDER);
      expect(html.indexOf("auth-lead")).toBeLessThan(
        html.indexOf("auth-provider"),
      );
      expect(html.indexOf("auth-provider")).toBeLessThan(html.indexOf(DIVIDER));
      expect(html.indexOf(DIVIDER)).toBeLessThan(html.indexOf("<form"));
    }
  });

  it("draws Google's standard colour G, and a neutral initial for others", () => {
    fixture.providers = [GOOGLE, { id: "acme", name: "acme" }];
    const html = render(<LoginPage />);
    for (const colour of ["#EA4335", "#4285F4", "#FBBC05", "#34A853"])
      expect(html).toContain(`fill="${colour}"`);
    expect(html).toMatch(
      /<button type="button" class="ui-button ui-button--secondary ui-button--lg auth-provider"><span class="auth-provider__mark" aria-hidden="true">A<\/span>Mit acme anmelden<\/button>/,
    );
  });

  it("says sign up on the register page and sign in on the login page (GEL-243)", () => {
    fixture.providers = [GOOGLE, { id: "acme", name: "acme" }];
    const register = render(<RegisterPage />);
    expect(register).toMatch(button("Über Google registrieren"));
    expect(register).toContain(">Mit acme registrieren</button>");
    expect(register).not.toContain("anmelden</button>");
    const login = render(<LoginPage />);
    expect(login).toMatch(button("Über Google anmelden"));
    expect(login).toContain(">Mit acme anmelden</button>");
    expect(login).not.toContain("registrieren</button>");
    setLocale("en", { persist: false });
    expect(render(<RegisterPage />)).toContain(">Sign up with Google</button>");
    expect(render(<RegisterPage />)).toContain(">Sign up with acme</button>");
    expect(render(<LoginPage />)).toContain(">Sign in with Google</button>");
  });

  it("speaks English too", () => {
    setLocale("en", { persist: false });
    fixture.providers = [GOOGLE];
    const html = render(<LoginPage />);
    expect(html).toContain("Sign in with Google</button>");
    expect(html).toContain('<p class="auth-divider">or</p>');
  });

  it("says why a provider sign-in came back to the login page", () => {
    fixture.search = { oidc_error: "cancelled" };
    let html = render(<LoginPage />);
    expect(html).toContain(
      '<p role="status" class="ui-form-error">Anmeldung abgebrochen.</p>',
    );
    expect(html).not.toContain('role="alert"');
    // In the form, where a failed sign-in would say why.
    expect(html.indexOf("<form")).toBeLessThan(html.indexOf("ui-form-error"));
    expect(html.indexOf("ui-form-error")).toBeLessThan(
      html.indexOf('type="submit"'),
    );
    fixture.search = { oidc_error: "account_unverified" };
    html = render(<LoginPage />);
    expect(html).toContain("dessen Adresse nie bestätigt wurde");
    setLocale("en", { persist: false });
    fixture.search = { oidc_error: "expired" };
    expect(render(<LoginPage />)).toContain(
      "The sign-in expired or was started in another browser.",
    );
  });

  it("shows a sign-in's other refusals on the register page without the code field", () => {
    fixture.search = { oidc_error: "failed" };
    const html = render(<RegisterPage />);
    expect(html).toContain(
      '<p role="status" class="ui-form-error">Die Anmeldung beim Anbieter hat nicht geklappt. Bitte noch einmal versuchen.</p>',
    );
    expect(html).not.toContain('id="invitation"');
  });
});

describe("an address that was never confirmed (GEL-40)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("shows help only with account mail, for the two refusals", () => {
    expect(confirmationHelpReason("email_unverified", undefined, true)).toBe(
      "email_unverified",
    );
    expect(confirmationHelpReason(null, "account_unverified", true)).toBe(
      "provider",
    );
    // A newer refusal on the page replaces the provider's.
    expect(
      confirmationHelpReason("invalid_credentials", "account_unverified", true),
    ).toBeNull();
    expect(
      confirmationHelpReason("email_unverified", "account_unverified", true),
    ).toBe("email_unverified");
    expect(confirmationHelpReason(null, "cancelled", true)).toBeNull();
    for (const mail of [false, undefined]) {
      expect(confirmationHelpReason("email_unverified", undefined, mail)).toBe(
        null,
      );
      expect(confirmationHelpReason(null, "account_unverified", mail)).toBe(
        null,
      );
    }
  });

  it("offers the mail and a new password after a provider refused", () => {
    fixture.mail = true;
    fixture.search = { oidc_error: "account_unverified" };
    const html = render(<LoginPage />);
    expect(html).toContain(
      "Zu dieser E-Mail-Adresse gibt es schon ein Konto, dessen Adresse nie bestätigt wurde. Bestätige sie, dann klappt auch die Anmeldung über den Anbieter.",
    );
    expect(html).not.toContain("Einstellungen → Sicherheit");
    expect(html).toContain(
      "Wir schicken dir einen Bestätigungslink an die Adresse oben.",
    );
    expect(html).toContain(">Bestätigungsmail senden</button>");
    expect(html).toMatch(
      /<a href="\/forgot-password" class="ui-button[^"]*">Passwort vergessen\?<\/a>/,
    );
    // In the form, before the sign-in button.
    expect(html.indexOf("Bestätigungsmail senden")).toBeLessThan(
      html.indexOf('type="submit"'),
    );
  });

  it("fills in the address the provider refused, ready to send (GEL-243)", () => {
    fixture.mail = true;
    fixture.search = {
      oidc_error: "account_unverified",
      email: "lena@example.test",
    };
    const html = render(<LoginPage />);
    expect(html).toMatch(/<input[^>]*id="email"[^>]*value="lena@example.test"/);
    expect(html).toContain(">Bestätigungsmail senden</button>");
    // The help holds the same address: its reset link carries it on.
    expect(html).toMatch(
      /<a href="\/forgot-password\?email=lena%40example.test" class="ui-button[^"]*">Passwort vergessen\?<\/a>/,
    );
  });

  it("starts with an empty address when nothing carried one", () => {
    fixture.mail = true;
    fixture.search = { oidc_error: "account_unverified" };
    expect(render(<LoginPage />)).toMatch(/<input[^>]*id="email"[^>]*value=""/);
  });

  it("keeps the old advice without account mail", () => {
    fixture.mail = false;
    fixture.search = { oidc_error: "account_unverified" };
    const html = render(<LoginPage />);
    expect(html).toContain("Einstellungen → Sicherheit");
    expect(html).not.toContain("Bestätigungsmail");
  });

  it("offers the mail again after a password sign-in, once a minute", () => {
    const html = render(
      <ConfirmationHelp
        reason="email_unverified"
        email="ada@example.com"
        onInvalidEmail={() => {}}
      />,
    );
    expect(html).toContain(
      "Keine Mail erhalten? Prüfe den Spam-Ordner oder sende den Link erneut.",
    );
    // The sign-in just sent one.
    expect(html).toMatch(
      /<button type="button" disabled=""[^>]*>Erneut senden \(60 s\)<\/button>/,
    );
    expect(html).not.toContain("forgot-password");
  });

  it("sends the typed address, trimmed, and only a usable one", async () => {
    const request = vi.fn<(email: string) => Promise<void>>(async () => {});
    expect(await sendConfirmationLink("  ", request)).toEqual({
      kind: "invalid",
      code: "required",
    });
    expect(await sendConfirmationLink("ada@", request)).toEqual({
      kind: "invalid",
      code: "invalid",
    });
    expect(request).not.toHaveBeenCalled();

    expect(await sendConfirmationLink(" ada@example.com ", request)).toEqual({
      kind: "sent",
    });
    expect(request).toHaveBeenCalledWith("ada@example.com");
  });

  it("waits as long as the server asks after too many requests", async () => {
    const limited = vi.fn<(email: string) => Promise<void>>(async () => {
      throw new ApiError("rate_limited", 429, "slow down", {}, 12.5);
    });
    expect(await sendConfirmationLink("ada@example.com", limited)).toEqual({
      kind: "failed",
      code: "rate_limited",
      retryAfter: 13,
    });
    const down = vi.fn<(email: string) => Promise<void>>(async () => {
      throw new TypeError("offline");
    });
    expect(await sendConfirmationLink("ada@example.com", down)).toEqual({
      kind: "failed",
      code: "internal",
      retryAfter: null,
    });
  });

  it("speaks English too", () => {
    setLocale("en", { persist: false });
    const html = render(
      <ConfirmationHelp reason="provider" email="" onInvalidEmail={() => {}} />,
    );
    expect(html).toContain(">Send confirmation email</button>");
    expect(html).toContain("Forgot your password?</a>");
  });
});
