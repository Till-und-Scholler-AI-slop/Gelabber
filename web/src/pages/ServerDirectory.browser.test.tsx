// Server settings › Verzeichnis: the server tag (GEL-98) belongs to a
// listed server only, the question and the required message (GEL-150) to
// one that takes requests.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { ListingSettings } from "../discover/types.ts";
import {
  refetchOnAccessChange,
  serverKeys,
  useServer,
  useUpdateServer,
} from "../servers/queries.ts";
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

const show = (server: Partial<ServerDetail> = {}) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ListingSettingsPanel
        server={
          {
            id: "s-film",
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
    .element(page.getByText(/Ein 18\+-Server steht nicht im Verzeichnis/))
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
  const saveLanguage = async () => {
    await userEvent.selectOptions(
      page.getByRole("combobox", { name: "Sprache" }),
      "en",
    );
    await userEvent.click(save());
    await expect.poll(sent).toHaveLength(1);
    expect(sent()[0]).toMatchObject({ language: "en", listed: false });
  };

  beforeEach(() => {
    film = {
      id: "s-film",
      name: "Filmclub",
      icon_url: null,
      role: "owner",
      owner_id: "u-ada",
      created_at: "2026-01-01T00:00:00Z",
      permissions: ["manage_server"],
      member_permissions: [],
      blocked: false,
      timeout_until: null,
      waiting_until: null,
      joins_pause: null,
      default_notify_level: "all",
      afk_channel_id: null,
      afk_timeout_s: 900,
      system_channel_id: null,
      banner_url: null,
      description: "Jeden Freitag ein Film.",
      role_choice: false,
      join_approval: false,
      join_request_prompt: null,
      join_message_required: false,
      needs_rules: false,
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
      welcome: null,
      directory_join_mode: null,
      channel_notices: [],
      forums: true,
      rules: null,
      members: [],
      channels: [],
      categories: [],
      roles: [],
      emoji: [],
    };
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
    await saveLanguage();
  });

  it("stays unlisted when someone else did, both changes heard as one", async () => {
    const client = await open();
    mark(true);
    mark(false);
    refetchOnAccessChange(client, "u-ada", scopeGeneration(), "s-film");
    await expect.element(listed()).not.toBeChecked();
    await saveLanguage();
  });

  it("drops an unsaved wish to list it", async () => {
    stored = { ...stored, listed: false };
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

it("edits the server's description, which General shows too (GEL-130)", async () => {
  const client = new QueryClient();
  const key = serverKeys.detail("u-ada", scopeGeneration(), "s-film");
  const server = {
    id: "s-film",
    name: "Filmclub",
    icon_url: null,
    description: "Filme aus aller Welt.",
    role: "owner",
    members: [],
  } as unknown as ServerDetail;
  client.setQueryData(key, server);
  const panel = (shown: ServerDetail) => (
    <QueryClientProvider client={client}>
      <ListingSettingsPanel
        server={shown}
        languages={[{ code: "de", name: "Deutsch", listings: 1 }]}
      />
    </QueryClientProvider>
  );
  const { rerender } = await render(panel(server));
  const description = page.getByRole("textbox", { name: "Beschreibung" });
  await expect.element(description).toHaveValue("Filme aus aller Welt.");

  // Saved under General meanwhile: the unsaved switch stays, the text follows.
  await userEvent.click(listed());
  await rerender(panel({ ...server, description: "Jeden Freitag." }));
  await expect.element(description).toHaveValue("Jeden Freitag.");
  await expect.element(listed()).not.toBeChecked();

  await userEvent.fill(description, "Jeden Samstag.");
  await userEvent.click(save());
  await expect
    .poll(() => client.getQueryData<ServerDetail>(key)?.description)
    .toBe("Jeden Samstag.");
  expect(sent()).toEqual([
    expect.objectContaining({ listed: false, description: "Jeden Samstag." }),
  ]);
});

it("needs a topic once the server is listed (GEL-168)", async () => {
  stored = {
    ...stored,
    listed: false,
    topic: null,
    listed_at: null,
  };
  await show();
  const topic = page.getByRole("combobox", { name: "Thema" });
  await userEvent.click(listed());
  await userEvent.click(save());
  await expect
    .element(topic)
    .toHaveAccessibleDescription("Bitte ein Thema wählen.");
  expect(sent()).toEqual([]);

  await userEvent.selectOptions(topic, "Musik");
  await expect
    .element(page.getByText("Deutsch · Musik · 0 Mitglieder"))
    .toBeVisible();
  await userEvent.click(save());
  await expect
    .poll(sent)
    .toEqual([expect.objectContaining({ listed: true, topic: "music" })]);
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

it("saves the question and the required message of a server that takes requests (GEL-150)", async () => {
  await show();
  const question = page.getByRole("textbox", { name: "Frage an Anfragende" });
  await expect.element(save()).toBeVisible();
  await expect.element(question).not.toBeInTheDocument();
  await userEvent.click(page.getByRole("radio", { name: /Auf Anfrage/ }));
  await userEvent.fill(question, "x".repeat(201));
  await userEvent.click(save());
  await expect
    .element(question)
    .toHaveAccessibleDescription(/Die Frage ist zu lang/);
  expect(sent()).toEqual([]);

  await userEvent.fill(question, " Was baust du? ");
  await userEvent.click(
    page.getByRole("switch", { name: "Nachricht erforderlich" }),
  );
  await userEvent.click(save());
  await expect.poll(sent).toEqual([
    expect.objectContaining({
      join_mode: "request",
      request_prompt: "Was baust du?",
      message_required: true,
    }),
  ]);
});

it("takes requests only while new members need approval, and keeps its own choice (GEL-153)", async () => {
  await show({ join_approval: true, join_request_prompt: "Wer bist du?" });
  await expect
    .element(page.getByText(/Das stellst du unter Einladungen ein/))
    .toBeVisible();
  expect(page.getByRole("radio").elements()).toEqual([]);
  expect(
    page.getByRole("textbox", { name: "Frage an Anfragende" }).query(),
  ).toBeNull();
  await userEvent.fill(
    page.getByRole("textbox", { name: "Beschreibung" }),
    "Jeden Samstag.",
  );
  await userEvent.click(save());
  await expect.poll(() => sent().length).toBe(1);
  expect(sent()[0]).toMatchObject({ join_mode: "open" });
  expect(sent()[0]).not.toHaveProperty("request_prompt");
});
