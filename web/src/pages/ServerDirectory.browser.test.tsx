// Server settings › Verzeichnis: what is chosen applies at once; the question
// to whoever asks to join (GEL-150) waits for the save bar.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { directoryKeys } from "../discover/queries.ts";
import type { ListingSettings } from "../discover/types.ts";
import {
  refetchOnAccessChange,
  serverKeys,
  useServer,
  useUpdateServer,
} from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ListingSettingsPanel } from "./ServerDirectory.tsx";
import { ServerProfile } from "./ServerProfile.tsx";
import { signIn } from "../auth/session.testing.ts";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";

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
    topic: "gaming",
    join_mode: "open",
    request_prompt: null,
    message_required: false,
    delisted: false,
    delisting: null,
    listed_at: "2026-12-01T00:00:00Z",
    tag: null,
    tag_emoji: null,
  };
  signIn("u-ada", "Ada");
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

const show = (server: Partial<ServerDetail> = {}) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ListingSettingsPanel
        server={
          {
            id: "s-film",
            owner_id: "u-ada",
            name: "Filmclub",
            icon_url: null,
            description: stored.description,
            join_approval: false,
            join_request_prompt: null,
            join_message_required: false,
            role: "owner",
            members: [],
            ...server,
          } as unknown as ServerDetail
        }
        languages={[{ code: "de", name: "Deutsch", listings: 1 }]}
        onEditDescription={() => {}}
      />
    </QueryClientProvider>,
  );
const tag = () => page.getByRole("textbox", { name: "Server-Tag" });
const listed = () => page.getByRole("switch", { name: /Im Verzeichnis/ });
const save = () => page.getByRole("button", { name: "Speichern" });

// GEL-264
it("says why an 18+ server cannot be listed", async () => {
  await show({ adult: true });
  await expect.element(listed()).toBeDisabled();
  await expect.element(listed()).not.toBeChecked();
  await expect
    .element(page.getByText(/18\+-Server stehen nicht im Verzeichnis/))
    .toBeVisible();
});

// The server unlists a server marked 18+ and does not list it again
// (GEL-264): the form must not send the old "listed" with the next save.
describe("a listed server marked 18+ and unmarked again", () => {
  let film: Record<string, unknown>;
  const mark = (adult: boolean) => {
    film = { ...film, adult };
    if (adult) stored = { ...stored, listed: false };
  };

  function Settings() {
    const { data } = useServer("s-film");
    const update = useUpdateServer("s-film");
    if (!data) return null;
    return (
      <>
        <button onClick={() => update.mutate({ adult: !data.adult })}>
          18+ {data.adult ? "an" : "aus"}
        </button>
        <ListingSettingsPanel
          server={data}
          languages={[
            { code: "de", name: "Deutsch", listings: 1 },
            { code: "en", name: "English", listings: 0 },
          ]}
          onEditDescription={() => {}}
        />
      </>
    );
  }
  const open = async () => {
    const client = new QueryClient();
    client.setQueryData(
      serverKeys.detail("u-ada", scopeGeneration(), "s-film"),
      film,
    );
    await render(
      <QueryClientProvider client={client}>
        <Settings />
      </QueryClientProvider>,
    );
    await expect.element(listed()).toBeChecked();
    return client;
  };

  beforeEach(() => {
    film = fakeServerDetail({
      id: "s-film",
      name: "Filmclub",
      icon_url: null,
      role: "owner",
      owner_id: "u-ada",
      created_at: "2026-01-01T00:00:00Z",
      permissions: ["manage_server"],
      description: "Jeden Freitag ein Film.",
    });
    const listing = remote.api.getMockImplementation()!;
    remote.api.mockImplementation(
      async (path: string, options?: { body?: { adult?: boolean } }) => {
        if (path.endsWith("/listing")) return listing(path, options);
        if (options?.body?.adult !== undefined) mark(options.body.adult);
        return path.endsWith("/s-film") ? film : [film];
      },
    );
  });

  it("stays unlisted when it was switched here", async () => {
    await open();
    await userEvent.click(page.getByRole("button", { name: "18+ aus" }));
    await userEvent.click(page.getByRole("button", { name: "18+ an" }));
    await expect.element(listed()).toBeEnabled();
    await expect.element(listed()).not.toBeChecked();
  });

  it("stays unlisted when someone else did, both changes heard as one", async () => {
    const client = await open();
    mark(true);
    mark(false);
    refetchOnAccessChange(client, "u-ada", scopeGeneration(), "s-film");
    await expect.element(listed()).not.toBeChecked();
  });

  it("drops a wish to list it that waits for a topic", async () => {
    stored = { ...stored, listed: false, topic: null };
    const client = new QueryClient();
    client.setQueryData(
      serverKeys.detail("u-ada", scopeGeneration(), "s-film"),
      film,
    );
    await render(
      <QueryClientProvider client={client}>
        <Settings />
      </QueryClientProvider>,
    );
    await userEvent.click(listed());
    await expect.element(listed()).toBeChecked();
    await userEvent.click(page.getByRole("button", { name: "18+ aus" }));
    await expect.element(listed()).not.toBeChecked();
    await userEvent.click(page.getByRole("button", { name: "18+ an" }));
    await expect.element(listed()).toBeEnabled();
    await expect.element(listed()).not.toBeChecked();
  });
});

/** The server's card, where the tag is edited. */
async function showCard() {
  const get = remote.api.getMockImplementation()!;
  remote.api.mockImplementation(async (path: string, options?: object) =>
    path.endsWith("/directory/status") || path.endsWith("/directory")
      ? { enabled: true, languages: [], topics: [] }
      : get(path, options),
  );
  const client = new QueryClient();
  client.setQueryData(directoryKeys.status("u-ada", scopeGeneration()), {
    enabled: true,
    languages: [],
    topics: [],
  });
  await render(
    <QueryClientProvider client={client}>
      <ServerProfile
        server={fakeServerDetail({
          id: "s-film",
          owner_id: "u-ada",
          name: "Filmclub",
          role: "owner",
          permissions: ["manage_server"],
          description: stored.description ?? "",
        })}
      />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("textbox", { name: "Servername" }))
    .toBeVisible();
}

it("saves the tag with its emoji (GEL-98)", async () => {
  await showCard();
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

it("offers the tag only while the server is listed", async () => {
  stored = { ...stored, listed: false };
  await showCard();
  await expect.poll(() => remote.api.mock.calls.length).toBeGreaterThan(0);
  await expect.element(tag()).not.toBeInTheDocument();
});

it("leaves the saved tag out of what it sends", async () => {
  stored = { ...stored, tag: "FILM", tag_emoji: "🎬" };
  await show();
  await userEvent.click(listed());
  await expect.poll(() => sent().length).toBe(1);
  expect(sent()[0]).toMatchObject({ listed: false });
  expect(sent()[0]).not.toHaveProperty("tag");
  expect(sent()[0]).not.toHaveProperty("tag_emoji");
});

it("needs a topic once the server is listed (GEL-168)", async () => {
  stored = {
    ...stored,
    listed: false,
    topic: null,
    listed_at: null,
  };
  await show();
  const topic = page.getByRole("combobox", { name: "Kategorie" });
  await userEvent.click(listed());
  await expect.element(topic).toHaveAccessibleDescription(/Kategorie/);
  expect(sent()).toEqual([]);

  await userEvent.selectOptions(topic, "Musik");
  await expect
    .element(page.getByText("Deutsch, Musik, 0 Mitglieder"))
    .toBeVisible();
  await expect
    .poll(sent)
    .toEqual([expect.objectContaining({ listed: true, topic: "music" })]);
});

it("saves the question and the required message of a server that takes requests (GEL-150)", async () => {
  await show();
  const question = page.getByRole("textbox", { name: "Frage an Anfragende" });
  await expect.element(listed()).toBeVisible();
  await expect.element(question).not.toBeInTheDocument();
  await userEvent.click(page.getByRole("radio", { name: /Auf Anfrage/ }));
  await expect
    .poll(sent)
    .toEqual([expect.objectContaining({ join_mode: "request" })]);
  await userEvent.click(
    page.getByRole("switch", { name: "Nachricht erforderlich" }),
  );
  await expect
    .poll(() => sent().at(-1))
    .toMatchObject({ message_required: true });
  const chosen = sent().length;
  await userEvent.fill(question, "x".repeat(201));
  await userEvent.click(save());
  await expect.element(question).toHaveAccessibleDescription(/zu lang/);
  expect(sent()).toHaveLength(chosen);

  await userEvent.fill(question, " Was baust du? ");
  await userEvent.click(save());
  await expect
    .poll(() => sent().at(-1))
    .toMatchObject({
      join_mode: "request",
      request_prompt: "Was baust du?",
    });
});

it("takes requests only while new members need approval, and keeps its own choice (GEL-153)", async () => {
  await show({ join_approval: true, join_request_prompt: "Wer bist du?" });
  await expect.element(page.getByText(/Einladungen/)).toBeVisible();
  expect(page.getByRole("radio").elements()).toEqual([]);
  expect(
    page.getByRole("textbox", { name: "Frage an Anfragende" }).query(),
  ).toBeNull();
  await userEvent.selectOptions(
    page.getByRole("combobox", { name: "Kategorie" }),
    "Musik",
  );
  await expect.poll(() => sent().length).toBe(1);
  expect(sent()[0]).toMatchObject({ join_mode: "open" });
  expect(sent()[0]).not.toHaveProperty("request_prompt");
});
