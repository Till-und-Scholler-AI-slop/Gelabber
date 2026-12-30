import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-273: the link mailed to the new address moves the account there.

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
const TOKEN = "f".repeat(64);
vi.mock("../auth/mail.ts", async (original) => ({
  ...(await original<typeof import("../auth/mail.ts")>()),
  useLinkToken: () => TOKEN,
}));

import { ApiError } from "../api/client.ts";
import { resetSessionForTests } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import { ConfirmEmailPage } from "./ConfirmEmailPage.tsx";
import { fakeUser } from "../auth/user.testing.ts";

const lena = fakeUser("u1", "Lena", {
  email: "lena@example.test",
  created_at: "2026-01-01T00:00:00Z",
});

/** The page opened from the mail; the confirmation answers `answer`. */
async function open(answer: () => Promise<unknown>) {
  api.mockImplementation((path: string) =>
    path === "/auth/email/confirm"
      ? answer()
      : Promise.resolve({ user: lena, csrf_token: "c" }),
  );
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/confirm-email",
        component: ConfirmEmailPage,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/confirm-email"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

const heading = (name: string) => page.getByRole("heading", { name });

beforeEach(() => {
  setLocale("de", { persist: false });
  api.mockReset();
});
afterEach(() => resetSessionForTests());

describe("the page of the confirmation link", () => {
  it("sends the token once and names the new address", async () => {
    useSession.setState({ status: "authenticated", user: lena });
    await open(() => Promise.resolve({ email: "neu@example.test" }));
    await expect.element(heading("E-Mail-Adresse geändert")).toBeVisible();
    await expect
      .element(
        page.getByText("Deine E-Mail-Adresse ist jetzt neu@example.test."),
      )
      .toBeVisible();
    const confirms = api.mock.calls.filter(
      ([path]) => path === "/auth/email/confirm",
    );
    expect(confirms).toEqual([
      ["/auth/email/confirm", { method: "POST", body: { token: TOKEN } }],
    ]);
    // A signed-in tab asks for its account again, with the new address.
    expect(api).toHaveBeenCalledWith("/auth/session");
    await expect
      .element(page.getByRole("link", { name: "Sicherheit öffnen" }))
      .toBeVisible();
  });

  it("says when the link expired or was used", async () => {
    await open(() =>
      Promise.reject(new ApiError("token_invalid", 410, "gone")),
    );
    await expect.element(heading("Link abgelaufen")).toBeVisible();
    await expect
      .element(
        page.getByText("Dieser Link ist abgelaufen oder wurde schon benutzt."),
      )
      .toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Zur Anmeldung" }))
      .toBeVisible();
  });

  it("says when another account took the address meanwhile", async () => {
    await open(() =>
      Promise.reject(
        new ApiError("email_taken", 409, "taken", { email: "taken" }),
      ),
    );
    await expect.element(heading("Adresse schon vergeben")).toBeVisible();
    await expect
      .element(
        page.getByText(
          "Diese Adresse gehört inzwischen zu einem anderen Konto. Deine bisherige Adresse bleibt.",
        ),
      )
      .toBeVisible();
  });

  it("names a server fault and tries again", async () => {
    const answers = [
      () =>
        Promise.reject(
          new ApiError("internal", 500, "", {}, null, {
            error: "internal",
            request_id: "0123456789abcdef",
          }),
        ),
      () => Promise.resolve({ email: "neu@example.test" }),
    ];
    await open(() => answers.shift()!());
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Auf dem Server ist etwas schiefgelaufen. Referenz: 0123456789abcdef",
      );
    await page.getByRole("button", { name: "Erneut versuchen" }).click();
    await expect.element(heading("E-Mail-Adresse geändert")).toBeVisible();
  });
});
