// GEL-101: leaving the profile page with unsaved changes asks first, through
// the router's real blocker and the app's confirm dialog.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { User } from "../auth/types.ts";

vi.mock("../auth/session.ts", () => ({
  claimProfileWrite: () => () => {},
  useProfileWrites: (select: (state: { pending: number }) => unknown) =>
    select({ pending: 0 }),
  updateProfile: vi.fn(),
  uploadAvatar: vi.fn(),
  uploadBanner: vi.fn(),
  chooseRecentAvatar: vi.fn(),
}));

import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { ProfileForm } from "./ProfileForm.tsx";

const ADA: User = {
  id: "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};

const question = page.getByRole("alertdialog", {
  name: "Ungespeicherte Änderungen verwerfen?",
});
const name = page.getByRole("textbox", { name: "Name" });

async function profilePage() {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/chat",
        component: () => <p>Kanal</p>,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/settings/profile",
        component: () => <ProfileForm user={ADA} />,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/settings/profile"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
  await expect.element(name).toHaveValue("Ada");
  return {
    path: () => router.state.location.pathname,
    leave: () => router.history.push("/chat"),
  };
}

beforeEach(() => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => Promise.resolve(Response.json([]))),
  );
  return () => vi.unstubAllGlobals();
});

describe("leaving the profile page", () => {
  it("asks with a changed name, and Abbrechen stays with the change", async () => {
    const { path, leave } = await profilePage();
    await userEvent.fill(name, "Grace");
    leave();
    await question.getByRole("button", { name: "Abbrechen" }).click();
    await expect.element(question).not.toBeInTheDocument();
    expect(path()).toBe("/settings/profile");
    await expect.element(name).toHaveValue("Grace");

    leave();
    await question.getByRole("button", { name: "Verwerfen" }).click();
    await expect.poll(path).toBe("/chat");
  });

  it("leaves at once without changes", async () => {
    const { path, leave } = await profilePage();
    leave();
    await expect.poll(path).toBe("/chat");
    expect(question.query()).toBeNull();
  });
});
