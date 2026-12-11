import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  search: {} as Record<string, unknown>,
  user: null as { email: string } | null,
  cooldown: 0,
}));

vi.mock("@tanstack/react-router", () => ({
  useSearch: () => fixture.search,
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));
vi.mock("../auth/session.ts", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: fixture.user }),
}));

vi.mock("../auth/useCooldown.ts", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  useCooldown: () => ({ seconds: fixture.cooldown, start: () => {} }),
}));

import { setLocale } from "../i18n/locale.ts";
import { ForgotPasswordPage, ResetMailSent } from "./ForgotPasswordPage.tsx";

const render = (page: ReactNode = <ForgotPasswordPage />) =>
  renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      {page}
    </QueryClientProvider>,
  );

beforeEach(() => {
  fixture.search = {};
  fixture.user = null;
  fixture.cooldown = 0;
});
afterEach(() => setLocale("de", { persist: false }));

describe("forgot password page", () => {
  it("fills in the signed-in account's address", () => {
    fixture.user = { email: "ada@example.org" };
    expect(render()).toContain('value="ada@example.org"');
  });

  it("prefers the address carried from the sign-in form", () => {
    fixture.user = { email: "ada@example.org" };
    fixture.search = { email: "bob@example.org" };
    expect(render()).toContain('value="bob@example.org"');
  });

  it("names the resend as registration does once the wait is over (GEL-243)", () => {
    const sent = (
      <ResetMailSent email="ada@example.org" onOtherAddress={() => {}} />
    );
    expect(render(sent)).toMatch(/<button[^>]*>Link erneut senden<\/button>/);
    setLocale("en", { persist: false });
    expect(render(sent)).toMatch(/<button[^>]*>Send link again<\/button>/);
    fixture.cooldown = 42;
    expect(render(sent)).toMatch(/<button[^>]*>Send again \(42 s\)<\/button>/);
  });
});
