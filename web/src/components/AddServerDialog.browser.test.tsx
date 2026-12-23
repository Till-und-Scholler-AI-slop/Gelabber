// "Server erstellen" from the rail's "+" (GEL-115): what was entered stays
// over "Zurück", the starter layouts (GEL-142), and the picture goes up once
// the server exists.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { serverKeys } from "../servers/queries.ts";
import type {
  Layout,
  Server,
  ServerDetail,
  StarterLayout,
} from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  createServer: vi.fn(),
  listStarterLayouts: vi.fn(),
  uploadServerIcon: vi.fn(),
  navigate: vi.fn(),
  listOwnRequests: vi.fn(),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, children }: { to: string; children: ReactNode }) => (
    <a href={to}>{children}</a>
  ),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  createServer: fixture.createServer,
  listStarterLayouts: fixture.listStarterLayouts,
  uploadServerIcon: fixture.uploadServerIcon,
}));

vi.mock("../discover/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/api.ts")>()),
  listOwnRequests: fixture.listOwnRequests,
}));

import { AddServerDialog } from "./ServerDialogs.tsx";
import { useConfirm } from "./confirm.ts";
import { clearToasts, useToasts } from "./toasts.ts";

const CREATED: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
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
  afk_timeout_s: 900,
  id: "s1",
  name: "Werkstatt",
  owner_id: "u1",
  icon_url: null,
  created_at: "2026-12-01T00:00:00Z",
  role: "owner",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const channel = (name: string, kind: "text" | "voice" = "text") => ({
  name,
  kind,
  category: 0,
  seen_by: null,
  talk_by: null,
});
const layout = (
  channels: Layout["channels"],
  roles: string[] = [],
): Layout => ({
  channels,
  categories: [{ name: "Kanäle", seen_by: null, talk_by: null }],
  roles: roles.map((name) => ({
    name,
    color: "none",
    icon: null,
    permissions: [],
  })),
});
const LAYOUTS: StarterLayout[] = [
  {
    id: "empty",
    name: "Leer",
    layout: layout([
      { ...channel("general"), starter_key: "general" },
      { ...channel("lounge", "voice"), starter_key: "living_room" },
    ]),
  },
  {
    id: "gaming",
    name: "Spielegruppe",
    layout: layout([channel("mitspieler-gesucht")], ["Stammspieler", "Gast"]),
  },
];

let client: QueryClient;
const onClose = vi.fn();
beforeEach(() => {
  for (const call of [...Object.values(fixture), onClose]) call.mockReset();
  clearToasts();
  client = new QueryClient();
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
  fixture.createServer.mockResolvedValue(CREATED);
  fixture.listOwnRequests.mockResolvedValue([]);
  fixture.listStarterLayouts.mockResolvedValue(LAYOUTS);
});

const crop = page.getByRole("dialog", { name: "Bild zuschneiden" });

/** The dialog at its empty create form. */
async function show() {
  await render(
    <QueryClientProvider client={client}>
      <AddServerDialog open onClose={onClose} />
    </QueryClientProvider>,
  );
  const choice = page.getByRole("button", { name: /^Server erstellen/ });
  await choice.click();
  return choice;
}

/** The form with a name, the crop dialog over it. */
async function pick() {
  const choice = await show();
  await page.getByLabelText("Name").fill("Werkstatt");
  const canvas = new OffscreenCanvas(600, 400);
  canvas.getContext("2d")!.fillRect(0, 0, 600, 400);
  await userEvent.upload(
    page.getByLabelText("Serverbild auswählen"),
    new File([await canvas.convertToBlob()], "bild.png", { type: "image/png" }),
  );
  await expect.element(crop).toBeVisible();
  return choice;
}

/** The form with a name and a cropped picture. */
async function enter() {
  const choice = await pick();
  await crop.getByRole("button", { name: "Anwenden" }).click();
  // "Entfernen" is there as long as a picture is.
  const picture = page.getByRole("button", { name: "Entfernen" });
  await expect.element(picture).toBeVisible();
  return { choice, picture };
}

it("closes only the crop dialog on Escape", async () => {
  await pick();
  await userEvent.keyboard("{Escape}");
  await expect.element(crop).not.toBeInTheDocument();
  await expect.element(page.getByLabelText("Name")).toHaveValue("Werkstatt");
  expect(useConfirm.getState().pending).toBeNull();
  expect(onClose).not.toHaveBeenCalled();
});

it.each(["", "Werkstatt"])(
  "stays open when the file chooser is dismissed, with the name %o",
  async (name) => {
    await show();
    await page.getByLabelText("Name").fill(name);
    // What a browser sends then; tests cannot dismiss the real chooser.
    page
      .getByLabelText("Serverbild auswählen")
      .element()
      .dispatchEvent(new Event("cancel", { bubbles: true }));
    expect(onClose).not.toHaveBeenCalled();
    expect(useConfirm.getState().pending).toBeNull();
    await expect.element(page.getByLabelText("Name")).toHaveValue(name);
  },
);

const create = () =>
  page.getByRole("button", { name: "Erstellen", exact: true }).click();
const layoutCard = (name: RegExp) => page.getByRole("radio", { name });

it("shows what each starter layout has and creates the chosen one", async () => {
  await show();
  const empty = layoutCard(/^Leer/);
  await expect.element(empty).toBeChecked();
  // The starter channels are named in the interface's language.
  await expect.element(empty).toHaveAccessibleName(/allgemein.*Wohnzimmer/);
  const gaming = layoutCard(/^Spielegruppe/);
  await expect
    .element(gaming)
    .toHaveAccessibleName(/mitspieler-gesucht.*Rollen: Stammspieler, Gast/);
  await gaming.click();
  await page.getByRole("button", { name: "Zurück" }).click();
  await page.getByRole("button", { name: /^Server erstellen/ }).click();
  await expect.element(gaming).toBeChecked();

  await page.getByLabelText("Name").fill("Raid");
  await create();
  await expect.poll(() => onClose).toHaveBeenCalledOnce();
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith(
    "Raid",
    "gaming",
  );
});

it("creates an empty server when the layouts did not load", async () => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  fixture.listStarterLayouts.mockRejectedValue(
    new ApiError("not_found", 404, "no such route"),
  );
  await show();
  await expect
    .element(page.getByLabelText("Name"))
    .toHaveAccessibleDescription("Mit #allgemein und einem Sprachkanal.");
  expect(page.getByRole("radio").elements()).toEqual([]);
  await page.getByLabelText("Name").fill("Werkstatt");
  await create();
  await expect.poll(() => onClose).toHaveBeenCalledOnce();
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith(
    "Werkstatt",
    "empty",
  );
});

const icon = () =>
  client.getQueryData<Server[]>(serverKeys.list("u1", scopeGeneration()))?.[0]
    ?.icon_url;

it("keeps the name and the picture over Zurück", async () => {
  const { choice, picture } = await enter();
  await page.getByRole("button", { name: "Zurück" }).click();
  await choice.click();
  await expect.element(page.getByLabelText("Name")).toHaveValue("Werkstatt");
  await expect.element(picture).toBeVisible();
});

it("uploads the picture to the server it created", async () => {
  fixture.uploadServerIcon.mockResolvedValue({
    ...CREATED,
    icon_url: "/api/server-icons/neu",
  });
  await enter();
  expect(fixture.uploadServerIcon).not.toHaveBeenCalled();
  await create();

  await expect.poll(icon).toBe("/api/server-icons/neu");
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith(
    "Werkstatt",
    "empty",
  );
  const [id, image] = fixture.uploadServerIcon.mock.lastCall!;
  expect(id).toBe("s1");
  const { width, height } = await createImageBitmap(image as Blob);
  expect([width, height]).toEqual([256, 256]);
  expect(useToasts.getState().toasts).toEqual([]);
});

it("opens the server when its picture fails, and says so once", async () => {
  fixture.uploadServerIcon.mockRejectedValue(
    new ApiError("network", 0, "offline"),
  );
  await enter();
  await create();

  await expect
    .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
    .toEqual([
      "Server erstellt, aber das Bild wurde nicht gespeichert. Du kannst es in den Servereinstellungen festlegen. Keine Verbindung zum Server.",
    ]);
  expect(onClose).toHaveBeenCalledOnce();
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId",
    params: { serverId: "s1" },
  });
});

it("leads to one's own requests to join while there are any (GEL-150)", async () => {
  const dialog = () =>
    render(
      <QueryClientProvider client={client}>
        <AddServerDialog open onClose={onClose} />
      </QueryClientProvider>,
    );
  const link = page.getByRole("link", { name: "Deine Beitrittsanfragen" });
  const none = await dialog();
  await expect.poll(() => client.isFetching()).toBe(0);
  await expect.element(link).not.toBeInTheDocument();
  await none.unmount();
  fixture.listOwnRequests.mockResolvedValue([{ server_id: "s2" }]);
  await dialog();
  await expect.element(link).toHaveAttribute("href", "/join-requests");
});
