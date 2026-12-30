import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";
import { errorMessage } from "../auth/rules.ts";
import type { OidcPending } from "../auth/types.ts";
import { setLocale } from "../i18n/locale.ts";
import type { PublicPages } from "../public/pages.ts";

const fixture = vi.hoisted(() => ({ token: "" }));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => () => Promise.resolve(),
  Link: ({
    children,
    to,
    className,
  }: {
    children: ReactNode;
    to: string;
    className?: string;
  }) => (
    <a href={to} className={className}>
      {children}
    </a>
  ),
}));
vi.mock("../auth/mail.ts", () => ({ useLinkToken: () => fixture.token }));

import { SignInNamePage } from "./SignInNamePage.tsx";

const TOKEN = "ab".repeat(32);
const LENA: OidcPending = {
  provider: { id: "google", name: "Google" },
  email: "lena@example.test",
  name: "Lena Example",
};

function render(
  pending?: OidcPending,
  error?: Error,
  instance?: { minAge: number | null; legal: PublicPages["legal"] },
): string {
  // A failed peek stays failed on mount instead of being fetched again.
  const client = new QueryClient({
    defaultOptions: { queries: { retryOnMount: false } },
  });
  if (instance) {
    client.setQueryData(["instance", "registration"], {
      mode: "open",
      min_age: instance.minAge,
    });
    client.setQueryData(["instance", "public-pages"], {
      landing: false,
      legal: instance.legal,
    });
  }
  if (pending) client.setQueryData(["oidc", "pending", TOKEN], pending);
  if (error)
    client
      .getQueryCache()
      .build(client, { queryKey: ["oidc", "pending", TOKEN] })
      .setState({ status: "error", error, fetchStatus: "idle" });
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <SignInNamePage />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  fixture.token = TOKEN;
});
afterEach(() => setLocale("de", { persist: false }));

describe("the name step of a first sign-in", () => {
  it("names the provider and the address, and suggests the provider's name", () => {
    const html = render(LENA);
    expect(html).toContain("<h1>Name wählen</h1>");
    expect(html).toContain(
      "Angemeldet mit Google als <strong>lena@example.test</strong>",
    );
    expect(html).toMatch(/<input[^>]*id="name"[^>]*value="Lena Example"/);
    expect(html).toMatch(/<button type="submit"[^>]*>Konto anlegen<\/button>/);
  });

  it("asks for the name as registration does, with its hint (GEL-243)", () => {
    const html = render(LENA);
    expect(html).toMatch(/<label[^>]*for="name"[^>]*>Name<\/label>/);
    expect(html).toContain("So sehen dich andere.");
    setLocale("en", { persist: false });
    const english = render(LENA);
    expect(english).toMatch(/<label[^>]*for="name"[^>]*>Name<\/label>/);
    expect(english).toContain("This is how others see you.");
  });

  it("suggests a username for the provider's name (GEL-269)", () => {
    expect(render(LENA)).toMatch(
      /<input[^>]*id="username"[^>]*value="lena\.example"/,
    );
  });

  it("starts with an empty name when the provider gave none", () => {
    const html = render({ ...LENA, name: null });
    expect(html).toMatch(/<input[^>]*id="name"[^>]*value=""/);
  });

  it("waits for the step without showing a form", () => {
    const html = render();
    expect(html).not.toContain("<form");
    expect(html).not.toContain("Anmeldung abgelaufen");
  });

  it("sends a visitor without a token back to sign in", () => {
    fixture.token = "";
    const html = render();
    expect(html).toContain('<h1 tabindex="-1">Anmeldung abgelaufen</h1>');
    expect(html).toContain(
      '<a href="/login" class="auth-link self-start">Zur Anmeldung</a>',
    );
    expect(html).not.toContain("<form");
  });

  it("sends a visitor back to sign in when the step is gone", () => {
    const html = render(undefined, new ApiError("token_invalid", 410, "gone"));
    expect(html).toContain('<h1 tabindex="-1">Anmeldung abgelaufen</h1>');
    expect(html).toContain(
      '<a href="/login" class="auth-link self-start">Zur Anmeldung</a>',
    );
    expect(html).not.toContain("<form");
  });

  it("offers a retry when the step could not be read", () => {
    const html = render(undefined, new ApiError("network", 0, "offline"));
    expect(html).toContain("<h1>Name wählen</h1>");
    expect(html).not.toContain("Anmeldung abgelaufen");
    expect(html).not.toContain("<form");
    expect(html).toContain(errorMessage("network"));
  });

  it("speaks English too", () => {
    setLocale("en", { persist: false });
    const html = render(LENA);
    expect(html).toContain("<h1>Choose your name</h1>");
    expect(html).toContain(
      "Signed in with Google as <strong>lena@example.test</strong>",
    );
    expect(html).toMatch(/>Create account<\/button>/);
  });
});

describe("what the new account accepts (GEL-251)", () => {
  it("asks for the minimum age and names the published pages", () => {
    const html = render(LENA, undefined, {
      minAge: 18,
      legal: { terms: { de: "/de/nutzungsbedingungen" } },
    });
    expect(html).toContain("Ich bin mindestens 18 Jahre alt");
    expect(html).toContain(
      'Wenn du ein Konto anlegst, akzeptierst du die <a href="/de/nutzungsbedingungen" target="_blank" rel="noopener noreferrer" class="auth-link">Nutzungsbedingungen</a></p>',
    );
  });

  it("asks nothing on an instance without either", () => {
    const html = render(LENA, undefined, { minAge: null, legal: {} });
    expect(html).not.toContain('id="age_confirmed"');
    expect(html).not.toContain("akzeptierst");
  });
});
