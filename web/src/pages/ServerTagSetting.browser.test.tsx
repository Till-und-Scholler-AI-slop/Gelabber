// Einstellungen → Profil: which server's tag the account wears (GEL-98).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import type { ServerTagChoices } from "../discover/serverTag.ts";
import { ServerTagSetting } from "./ServerTagSetting.tsx";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));

const FILM = {
  server_id: "s-film",
  name: "Filmclub",
  icon_url: null,
  text: "FILM",
  emoji: "🎬",
};
let stored: ServerTagChoices;
let directory: boolean;
let refuse: boolean;
const calls = (path: string) =>
  server.api.mock.calls.filter(([called]) => called === path);

beforeEach(() => {
  stored = { server_id: null, tags: [FILM] };
  directory = true;
  refuse = false;
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u-ada",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  server.api.mockImplementation(
    async (
      path: string,
      options?: { method?: string; body?: { server_id: string | null } },
    ) => {
      if (path === "/directory")
        return { enabled: directory, languages: [], topics: [] };
      if (options?.method === "PUT") {
        if (refuse)
          throw new ApiError("validation_failed", 422, "Refused", {
            server_id: "unavailable",
          });
        stored = { ...stored, server_id: options.body!.server_id };
      }
      return stored;
    },
  );
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  server.api.mockReset();
});

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ServerTagSetting />
    </QueryClientProvider>,
  );
const choice = () => page.getByRole("combobox", { name: /Tag hinter/ });

it("wears no tag until one is chosen, and says who sees the membership", async () => {
  await show();
  await expect.element(choice()).toHaveValue("");
  await expect
    .element(page.getByText(/sehen damit auch, dass du zu diesem Server/))
    .toBeVisible();

  await userEvent.selectOptions(choice(), "🎬 FILM · Filmclub");
  await expect.poll(() => stored.server_id).toBe("s-film");
  await expect.element(choice()).toHaveValue("s-film");

  await userEvent.selectOptions(choice(), "Kein Tag");
  await expect.poll(() => stored.server_id).toBeNull();
});

it("goes back to what is worn when the choice is refused", async () => {
  await show();
  refuse = true;
  await userEvent.selectOptions(choice(), "🎬 FILM · Filmclub");
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Die Auswahl konnte nicht gespeichert werden.");
  await expect.element(choice()).toHaveValue("");
});

it("says that a chosen tag does not show at the moment", async () => {
  stored = { server_id: "s-film", tags: [] };
  await show();
  await expect.element(choice()).toHaveValue("s-film");
  await expect
    .element(choice())
    .toHaveAccessibleDescription(/nicht im Verzeichnis/);
});

it("is absent while the directory is off or no server has a tag", async () => {
  directory = false;
  const screen = await show();
  await expect.poll(() => calls("/directory").length).toBe(1);
  await expect.element(choice()).not.toBeInTheDocument();
  expect(calls("/me/server-tag")).toHaveLength(0);
  await screen.unmount();

  directory = true;
  stored = { server_id: null, tags: [] };
  await show();
  await expect.poll(() => calls("/me/server-tag").length).toBe(1);
  await expect.element(choice()).not.toBeInTheDocument();
});
