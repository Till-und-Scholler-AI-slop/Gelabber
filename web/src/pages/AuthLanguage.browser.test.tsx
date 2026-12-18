import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));

import { register } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import {
  currentLocale,
  LOCALE_STORAGE_KEY,
  setLocale,
} from "../i18n/locale.ts";
import { AuthFrame } from "./AuthLayout.tsx";

const NO_CONSENT = { accept_terms: false, age_confirmed: false };

const lena: User = {
  id: "u1",
  email: "lena@example.com",
  name: "Lena",
  username: "lena",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};

function SignInCard() {
  const t = useT(auth);
  return <h1>{t("notFound.home")}</h1>;
}

/** The front-door frame around a card that speaks the UI language. */
async function frame() {
  const root = createRootRoute({
    component: () => (
      <AuthFrame>
        <SignInCard />
      </AuthFrame>
    ),
  });
  const router = createRouter({
    routeTree: root,
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  const client = new QueryClient();
  client.setQueryData(["instance", "public-pages"], {
    landing: false,
    legal: { privacy: { de: "/de/datenschutz", en: "/en/privacy" } },
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: "Zur Startseite" }))
    .toBeVisible();
}

const button = (name: string) =>
  page.getByRole("group", { name: /Sprache|Language/ }).getByRole("button", {
    name,
  });

beforeEach(() => {
  setLocale("de", { persist: false });
  localStorage.removeItem(LOCALE_STORAGE_KEY);
  useSession.setState({ status: "anonymous", user: null });
});
afterEach(() => {
  api.mockReset();
  useSession.setState({ status: "unknown", user: null });
  setLocale("de", { persist: false });
  localStorage.removeItem(LOCALE_STORAGE_KEY);
});

describe("the language switch before sign-in", () => {
  it("switches the page at once and remembers it on this device", async () => {
    await frame();
    await expect
      .element(button("Deutsch"))
      .toHaveAttribute("aria-pressed", "true");

    await button("English").click();

    await expect
      .element(page.getByRole("heading", { name: "Go to the start page" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Privacy" }))
      .toHaveAttribute("href", "/en/privacy");
    await expect
      .element(button("English"))
      .toHaveAttribute("aria-pressed", "true");
    expect(document.documentElement.lang).toBe("en");
    expect(localStorage.getItem(LOCALE_STORAGE_KEY)).toBe("en");
    expect(api).not.toHaveBeenCalled();
  });

  it("creates an account registered afterwards in the chosen language", async () => {
    await frame();
    await button("English").click();
    await expect
      .element(button("English"))
      .toHaveAttribute("aria-pressed", "true");

    api.mockResolvedValue({ user: { ...lena, locale: "en" }, csrf_token: "c" });
    await register(
      "lena@example.com",
      "password123",
      "Lena",
      "lena",
      {},
      NO_CONSENT,
    );

    expect(api).toHaveBeenCalledWith(
      "/auth/register",
      expect.objectContaining({
        body: expect.objectContaining({ locale: "en" }),
      }),
    );
  });

  it("saves the account's language when someone is signed in", async () => {
    useSession.setState({ status: "authenticated", user: lena });
    api.mockResolvedValue({ locale: "en" });
    await frame();

    await button("English").click();

    expect(api).toHaveBeenCalledWith("/me/locale", {
      method: "PUT",
      body: { locale: "en" },
    });
    await expect.poll(() => useSession.getState().user?.locale).toBe("en");
    expect(currentLocale()).toBe("en");
  });
});
