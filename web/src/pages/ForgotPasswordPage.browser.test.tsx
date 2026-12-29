import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
// The next mail may go out at once instead of after a minute.
vi.mock("../auth/useCooldown.ts", async (original) => ({
  ...(await original<typeof import("../auth/useCooldown.ts")>()),
  RESEND_COOLDOWN_S: 0,
}));

import { ApiError } from "../api/client.ts";
import { ForgotPasswordPage } from "./ForgotPasswordPage.tsx";

afterEach(() => api.mockReset());

async function mount() {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/auth/forgot-password",
        component: ForgotPasswordPage,
      }),
    ]),
    history: createMemoryHistory({
      initialEntries: ["/auth/forgot-password"],
    }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

// GEL-219: a server without a mailer answers the request 404, also when
// the page asked before it knew.
it("says who resets the password when the server has no mail for the request", async () => {
  api.mockImplementation(async (path: string) => {
    if (path === "/auth/mail") return { enabled: true };
    throw new ApiError("not_found", 404, "Not found");
  });
  await mount();
  await page.getByLabelText("E-Mail-Adresse").fill("lena@example.com");
  await userEvent.click(page.getByRole("button", { name: "Link schicken" }));
  await expect
    .element(
      page.getByText(
        "Diese Instanz verschickt keine E-Mails. Bitte die Person, die sie betreibt, dein Passwort zurückzusetzen.",
      ),
    )
    .toBeVisible();
  await expect
    .element(page.getByRole("heading", { name: "Passwort vergessen" }))
    .toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Link schicken" }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("link", { name: "Zurück zur Anmeldung" }))
    .toBeVisible();
});

it("says why no second mail went out", async () => {
  api.mockImplementation(async (path: string) =>
    path === "/auth/mail" ? { enabled: true } : undefined,
  );
  await mount();
  await page.getByLabelText("E-Mail-Adresse").fill("lena@example.com");
  await userEvent.click(page.getByRole("button", { name: "Link schicken" }));
  const again = page.getByRole("button", { name: "Link erneut senden" });
  await expect.element(again).toBeEnabled();
  api.mockRejectedValue(
    new ApiError("internal", 500, "", {}, null, {
      error: "internal",
      request_id: "0123456789abcdef",
    }),
  );
  await userEvent.click(again);
  await expect
    .element(
      page.getByText(
        "Auf dem Server ist etwas schiefgelaufen. Referenz: 0123456789abcdef",
      ),
    )
    .toBeVisible();
});
