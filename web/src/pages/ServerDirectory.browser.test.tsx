// Server settings › Verzeichnis: the server tag (GEL-98) belongs to a
// listed server only.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import type { ListingSettings } from "../discover/types.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ListingSettingsPanel } from "./ServerDirectory.tsx";

const remote = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: remote.api,
}));

let stored: ListingSettings;
const sent = () =>
  remote.api.mock.calls
    .filter(([, options]) => options?.method === "PUT")
    .map(([, options]) => options.body);

beforeEach(() => {
  stored = {
    listed: true,
    description: "Jeden Freitag ein Film.",
    language: "de",
    join_mode: "open",
    delisted: false,
    delisting: null,
    listed_at: "2026-12-01T00:00:00Z",
    tag: null,
    tag_emoji: null,
  };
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
  remote.api.mockImplementation(
    async (_path: string, options?: { body?: Partial<ListingSettings> }) => {
      if (options?.body)
        stored = {
          ...stored,
          ...options.body,
          tag: options.body.tag || null,
          tag_emoji: options.body.tag_emoji || null,
        };
      return stored;
    },
  );
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  remote.api.mockReset();
});

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ListingSettingsPanel
        server={
          {
            id: "s-film",
            name: "Filmclub",
            icon_url: null,
            role: "owner",
            members: [],
          } as unknown as ServerDetail
        }
        languages={[{ code: "de", name: "Deutsch", listings: 1 }]}
      />
    </QueryClientProvider>,
  );
const tag = () => page.getByRole("textbox", { name: "Server-Tag" });
const listed = () => page.getByRole("switch", { name: /Im Verzeichnis/ });
const save = () => page.getByRole("button", { name: "Speichern" });

it("saves the tag with its emoji", async () => {
  await show();
  await userEvent.fill(tag(), "Kinos");
  await userEvent.click(save());
  await expect
    .element(tag())
    .toHaveAccessibleDescription(/2 bis 4 Buchstaben oder Ziffern/);
  await expect.element(tag()).toHaveAttribute("aria-invalid", "true");
  expect(sent()).toEqual([]);

  await userEvent.fill(tag(), " FILM ");
  await userEvent.click(page.getByRole("button", { name: "Emoji wählen" }));
  const picker = page.getByRole("dialog", { name: "Emoji für das Server-Tag" });
  await userEvent.fill(picker.getByRole("searchbox"), "Filmklappe");
  await userEvent.keyboard("{Enter}");
  // Picking is no submit of the form around the picker.
  expect(sent()).toEqual([]);
  await userEvent.click(save());
  await expect
    .poll(sent)
    .toEqual([expect.objectContaining({ tag: "FILM", tag_emoji: "🎬" })]);
});

it("offers the tag only while the server is listed, and keeps it", async () => {
  stored = { ...stored, tag: "FILM", tag_emoji: "🎬" };
  await show();
  await expect.element(tag()).toHaveValue("FILM");
  await userEvent.click(listed());
  await expect.element(tag()).not.toBeInTheDocument();
  await userEvent.click(save());
  await expect.poll(() => sent().length).toBe(1);
  expect(sent()[0]).not.toHaveProperty("tag");
  expect(sent()[0]).not.toHaveProperty("tag_emoji");
});

it("hides the tag on a v0.28 server, which has none", async () => {
  stored = { ...stored, tag: undefined, tag_emoji: undefined };
  await show();
  await expect.element(listed()).toBeVisible();
  await expect.element(tag()).not.toBeInTheDocument();
});

it("resets the listing to what is saved, without a question (GEL-134)", async () => {
  await show();
  const about = page.getByRole("textbox", { name: "Beschreibung" });
  const reset = page.getByRole("button", { name: "Zurücksetzen" });
  await expect.element(about).toHaveValue("Jeden Freitag ein Film.");
  await expect.element(reset).not.toBeInTheDocument();
  await userEvent.fill(about, "Jeden Samstag ein Film.");
  await userEvent.click(reset);
  await expect.element(about).toHaveValue("Jeden Freitag ein Film.");
  await expect.element(reset).not.toBeInTheDocument();
  await expect.element(save()).toBeDisabled();
  expect(sent()).toEqual([]);
});
