import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));

import "../index.css";
import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { UsernamePrompt } from "./UsernamePrompt.tsx";

const LENA: User = {
  id: "lena",
  email: "lena@example.com",
  name: "Lena",
  username: "lena4821",
  username_chosen: false,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  locale: "de",
};

const dialog = () =>
  page.getByRole("dialog", { name: "Wähle deinen Benutzernamen" });
const field = () => dialog().getByLabelText("Benutzername");
const saved = () => api.mock.calls.map(([, options]) => options.body);

/** The prompt for whoever the session store holds, as the shell mounts it. */
function Shell() {
  const user = useSession((state) => state.user);
  return user ? <UsernamePrompt user={user} /> : null;
}
const show = (user: User = LENA) => {
  useSession.setState({ status: "authenticated", user });
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <Shell />
    </QueryClientProvider>,
  );
};

beforeEach(() => {
  api.mockReset();
  api.mockImplementation((_path, { body }) =>
    Promise.resolve({ ...LENA, ...body, username_chosen: true }),
  );
});
afterEach(() => {
  useVoice.setState({ ...IDLE_VOICE });
  useSession.setState({ status: "unknown", user: null });
});

describe("the one-time username prompt (GEL-269)", () => {
  it("saves the picked username and is done", async () => {
    await show();
    await expect.element(field()).toHaveValue("lena4821");
    await field().fill("@Lena");
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect.element(dialog()).not.toBeInTheDocument();
    expect(api).toHaveBeenCalledWith("/me", {
      method: "PATCH",
      body: { username: "lena" },
    });
    expect(useSession.getState().user?.username).toBe("lena");
  });

  it("stays open with the reason when the username is taken", async () => {
    api.mockRejectedValue(
      new ApiError("validation_failed", 422, "", { username: "taken" }),
    );
    await show();
    await field().fill("lena");
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect
      .element(field())
      .toHaveAccessibleDescription("Dieser Benutzername ist vergeben.");
    await expect
      .element(dialog().getByRole("button", { name: "@lena4821 behalten" }))
      .toBeVisible();
  });

  it("keeps the generated one on its button and on Escape", async () => {
    const first = await show();
    await dialog().getByRole("button", { name: "@lena4821 behalten" }).click();
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect.poll(saved).toEqual([{ username_chosen: true }]);
    await first.unmount();

    await show();
    await field().fill("lena");
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect
      .poll(saved)
      .toEqual([{ username_chosen: true }, { username_chosen: true }]);
  });

  it("keeps the generated one when it is saved unchanged", async () => {
    await show();
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect.element(dialog()).not.toBeInTheDocument();
    expect(saved()).toEqual([{ username_chosen: true }]);
  });

  it("does not ask an account that picked one", async () => {
    await show({ ...LENA, username_chosen: true });
    expect(dialog().query()).toBeNull();
  });

  it("waits for the end of a call", async () => {
    useVoice.setState({ ...IDLE_VOICE, status: "joined" });
    await show();
    expect(dialog().query()).toBeNull();
    useVoice.setState({ ...IDLE_VOICE });
    await expect.element(dialog()).toBeVisible();
    expect(api).not.toHaveBeenCalled();
  });
});
