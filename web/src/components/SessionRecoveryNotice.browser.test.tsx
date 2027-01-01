import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSessionProblems } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import { NO_PUBLIC_PAGES, type PublicPages } from "../public/pages.ts";

const fixture = vi.hoisted(() => ({ pages: undefined as unknown }));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ to, ...props }: { to: string } & Record<string, unknown>) => (
    <a href={to} {...props} />
  ),
}));
vi.mock("../public/pages.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../public/pages.ts")>()),
  usePublicPages: () => fixture.pages,
}));

import { SessionRecoveryNotice } from "./SessionRecoveryNotice.tsx";

const STATUS = "https://status.example.org/";

beforeEach(() => {
  fixture.pages = NO_PUBLIC_PAGES satisfies PublicPages;
  // The session check failed at start and is still unknown.
  useSession.setState({ status: "unknown" });
  useSessionProblems.setState({ bootstrap: "down" });
});
afterEach(() => {
  useSessionProblems.setState({ bootstrap: null });
  setLocale("de", { persist: false });
});

const show = () =>
  render(
    <SessionRecoveryNotice>
      <p>page</p>
    </SessionRecoveryNotice>,
  );
const heading = () =>
  page.getByRole("heading", { name: "Server antwortet nicht" });

// GEL-308: the card "Server antwortet nicht" leads to the status page.
describe("the card while the server does not answer", () => {
  it("links the instance's status page in a new tab", async () => {
    fixture.pages = { ...NO_PUBLIC_PAGES, statusUrl: STATUS };
    await show();
    await expect.element(heading()).toBeVisible();
    const link = page.getByRole("link", { name: "Status ansehen" });
    await expect.element(link).toHaveAttribute("href", STATUS);
    await expect.element(link).toHaveAttribute("target", "_blank");
    await expect.element(link).toHaveAttribute("rel", "noopener noreferrer");
    setLocale("en", { persist: false });
    await expect
      .element(page.getByRole("link", { name: "View status" }))
      .toHaveAttribute("href", STATUS);
  });

  // GEL-1102: a check every 2 s must not read as news every 2 s.
  it("says that it is trying once, over checks that follow closely", async () => {
    const wait = (ms: number | null) =>
      useSessionProblems.setState({
        checking: ms === null,
        retryAt: ms === null ? null : Date.now() + ms,
      });
    wait(2_000);
    await show();
    const status = page.getByRole("status");
    const button = page.getByRole("button", { name: "Jetzt erneut versuchen" });
    await expect.element(status).toHaveTextContent("Wird geprüft …");
    const changes: string[] = [];
    const card = document.querySelector(".lr-auth-card")!;
    const seen = new MutationObserver(() => changes.push(card.textContent));
    seen.observe(card, { subtree: true, childList: true, characterData: true });
    for (const ms of [null, 2_300, null, 1_700, null]) {
      wait(ms);
      await expect.element(button).toBeEnabled();
    }
    seen.disconnect();
    expect(changes).toEqual([]);
    wait(15_000);
    await expect
      .element(status)
      .toHaveTextContent("Neuer Versuch in 15 Sekunden");
  });

  it("has no such link without a status address", async () => {
    await show();
    await expect.element(heading()).toBeVisible();
    expect(page.getByRole("link", { name: "Status ansehen" }).query()).toBe(
      null,
    );
  });
});
