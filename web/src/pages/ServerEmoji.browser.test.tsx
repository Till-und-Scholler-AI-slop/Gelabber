import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { ApiError } from "../api/client.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { serverKeys, useServer } from "../servers/queries.ts";
import type {
  Permission,
  ServerDetail,
  ServerEmoji,
} from "../servers/types.ts";
import { AuditLog } from "./ServerAuditLog.tsx";
import { ServerEmojiList } from "./ServerEmoji.tsx";

const emoji = (id: string, name: string, uploader_id: string | null) => ({
  id,
  name,
  url: "data:,",
  uploader_id,
  created_at: "2026-12-19T10:00:00Z",
});

const detail = (
  permissions: Permission[],
  list: ServerEmoji[],
): ServerDetail => ({
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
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
  id: "s1",
  name: "Filmclub",
  owner_id: "lena",
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions,
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [
    {
      user_id: "u1",
      name: "Ada",
      username: "ada",
      avatar_url: null,
      role: "member",
      role_ids: [],
      joined_at: "2026-01-01T00:00:00Z",
      deactivated: false,
      bot: false,
    } as unknown as ServerDetail["members"][number],
  ],
  roles: [],
  emoji: list,
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

beforeEach(() => {
  sent.api.mockReset();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

function Section() {
  const { data } = useServer("s1");
  return data ? <ServerEmojiList server={data} emoji={data.emoji!} /> : null;
}

async function show(
  permissions: Permission[],
  list: ServerEmoji[],
  below?: ReactNode,
) {
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  client.setQueryData(
    serverKeys.detail("u1", scopeGeneration(), "s1"),
    detail(permissions, list),
  );
  return render(
    <QueryClientProvider client={client}>
      <Section />
      {below}
      <ConfirmHost />
    </QueryClientProvider>,
  );
}

/** A picture of `width`×`height` in a file called `name`. */
async function file(name: string, width: number, height: number) {
  const canvas = new OffscreenCanvas(width, height);
  canvas.getContext("2d")!.fillRect(0, 0, width, height);
  return new File([await canvas.convertToBlob()], name, { type: "image/png" });
}

const pick = async (picked: File) =>
  userEvent.upload(page.getByLabelText("Bild für das Emoji auswählen"), picked);
const rows = () =>
  page
    .getByRole("listitem")
    .elements()
    .map((row) => row.textContent);
const name = page.getByRole("textbox", { name: "Name" });

describe("a server's own emoji in its settings (GEL-349)", () => {
  it("lists name, uploader and date to every member, and no way to change them", async () => {
    await show(
      ["send_messages"],
      [emoji("e1", "fest", "u1"), emoji("e2", "party", null)],
    );
    expect(rows()).toEqual([":fest:Ada · 19.12.2026", ":party:19.12.2026"]);
    await expect.element(page.getByText("2 von 50")).toBeVisible();
    expect(page.getByRole("button").elements()).toEqual([]);
  });

  it("adds one, named after its file and scaled down whole", async () => {
    await show(["manage_server"], []);
    await expect
      .element(page.getByText("Dieser Server hat noch keine eigenen Emojis."))
      .toBeVisible();
    sent.api.mockResolvedValueOnce(emoji("e1", "party_time", "u1"));
    await pick(await file("party time.png", 256, 64));
    await expect.element(name).toHaveValue("party_time");
    await userEvent.click(
      page.getByRole("button", { name: "Hinzufügen", exact: true }),
    );
    await vi.waitFor(() =>
      expect(rows()).toEqual([":party_time:Ada · 19.12.2026"]),
    );
    const [path, request] = sent.api.mock.calls[0]!;
    expect(path).toBe("/servers/s1/emoji?name=party_time");
    const uploaded = await createImageBitmap(request.body);
    expect([uploaded.width, uploaded.height]).toEqual([128, 32]);
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  });

  it("asks for another name where it cannot be, and keeps the dialog", async () => {
    await show(["manage_server"], [emoji("e1", "party", "u1")]);
    await pick(await file("p.png", 32, 32));
    await userEvent.click(
      page.getByRole("button", { name: "Hinzufügen", exact: true }),
    );
    await expect
      .element(page.getByText(/^Nur 2 bis 32 Buchstaben/))
      .toBeVisible();
    expect(sent.api).not.toHaveBeenCalled();
    sent.api.mockRejectedValueOnce(
      new ApiError("validation_failed", 422, "taken", { name: "taken" }),
    );
    await name.fill("Party");
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByText("Ein Emoji dieses Servers heißt schon so."))
      .toBeVisible();
    await expect.element(name).toHaveValue("Party");
  });

  it("refuses a file that is too heavy or no picture before any upload", async () => {
    await show(["manage_server"], []);
    await pick(new File([new Uint8Array(256 * 1024 + 1)], "a.png"));
    await expect
      .element(page.getByText("Das Bild darf höchstens 256 KiB groß sein."))
      .toBeVisible();
    await pick(new File(["<svg/>"], "a.svg"));
    await expect
      .element(page.getByText(/^Dieses Bild kann der Browser nicht lesen/))
      .toBeVisible();
    expect(sent.api).not.toHaveBeenCalled();
  });

  it("renames and, after a question, deletes", async () => {
    await show(["manage_server"], [emoji("e1", "party", "u1")]);
    sent.api.mockResolvedValueOnce(emoji("e1", "fest", "u1"));
    await userEvent.click(
      page.getByRole("button", { name: ":party: umbenennen" }),
    );
    await name.fill("fest");
    await userEvent.keyboard("{Enter}");
    await userEvent.click(page.getByRole("button", { name: ":fest: löschen" }));
    expect(sent.api.mock.calls).toEqual([
      ["/servers/s1/emoji/e1", { method: "PATCH", body: { name: "fest" } }],
    ]);
    sent.api.mockResolvedValueOnce(null);
    await userEvent.click(
      page.getByRole("button", { name: "Löschen", exact: true }),
    );
    await vi.waitFor(() => expect(rows()).toEqual([]));
    expect(sent.api).toHaveBeenLastCalledWith("/servers/s1/emoji/e1", {
      method: "DELETE",
    });
  });

  it("shows the change in the audit log below", async () => {
    let entries: unknown[] = [];
    sent.api.mockImplementation(async (path: string) => {
      if (path.startsWith("/servers/s1/audit")) return { entries, next: null };
      entries = [
        {
          id: 1,
          action: "server.emoji_delete",
          actor: { id: "u1", name: "Ada", avatar_url: null },
          user: null,
          target: { id: "e1", name: "party" },
          changes: null,
          reason: null,
          created_at: "2026-12-19T11:00:00Z",
        },
      ];
      return null;
    });
    const list = [emoji("e1", "party", "u1")];
    await show(
      ["manage_server"],
      list,
      <AuditLog server={detail(["manage_server"], list)} />,
    );
    await expect.element(page.getByText("Noch keine Einträge.")).toBeVisible();
    await userEvent.click(
      page.getByRole("button", { name: ":party: löschen" }),
    );
    await userEvent.click(
      page.getByRole("button", { name: "Löschen", exact: true }),
    );
    await expect
      .element(page.getByText("Ada hat das Emoji party gelöscht"))
      .toBeVisible();
  });

  it("adds no more once the server is full", async () => {
    const full = Array.from({ length: 50 }, (_, n) =>
      emoji(`e${n}`, `n_${n}`, "u1"),
    );
    await show(["manage_server"], full);
    await expect
      .element(page.getByText("Dieser Server hat schon 50 Emojis."))
      .toBeVisible();
    await expect
      .element(page.getByRole("button", { name: "Emoji hinzufügen" }))
      .toBeDisabled();
  });
});
