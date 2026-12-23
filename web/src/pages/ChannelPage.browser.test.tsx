// A channel that goes away under the reader (GEL-278): the real channel
// page and gateway bridge in a router, fed by a gateway on a fake socket.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { SocketLike } from "../ws/client.ts";

const wire = vi.hoisted(() => ({
  gateway: null as unknown,
  socket: null as unknown,
  /** Whether the pane's channel has no messages, for its start. */
  empty: false,
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => wire.gateway,
}));
// The pane as far as the page decides it: whether the composer's field or
// a line why not shows (Composer.test.tsx draws the line), reacting, and
// what the channel's start shows under its first line, and whether a
// former member's message offers "Konto sperren" (MessageRow tests the row).
vi.mock("../components/MessagePane.tsx", async () => {
  const { useContext } = await import("react");
  const { BanAuthor } = await import("../components/messagePaneContext.ts");
  return {
    MessagePane: (props: {
      title: ReactNode;
      about?: ReactNode;
      channelName: string;
      canSend: boolean;
      readOnlyNote?: string;
      preview?: { writes: boolean };
      canReact: boolean;
      start?: (empty: boolean) => ReactNode;
    }) => {
      const banAuthor = useContext(BanAuthor);
      return (
        <>
          <header>{props.title}</header>
          {props.about}
          <p>Kanal {props.channelName}</p>
          <section aria-label="Anfang">{props.start?.(wire.empty)}</section>
          {props.canSend ? (
            <textarea aria-label="Nachricht" />
          ) : (
            <p>{props.readOnlyNote ?? "Ohne Grund"}</p>
          )}
          {props.canReact ? <button type="button">Reagieren</button> : null}
          {props.preview ? (
            <p>Zeilen nur ansehen{props.preview.writes ? ", schreibt" : ""}</p>
          ) : null}
          {banAuthor ? (
            <button
              type="button"
              onClick={() => banAuthor({ id: "kai", name: "Kai" })}
            >
              Konto sperren
            </button>
          ) : null}
        </>
      );
    },
  };
});
vi.mock("../components/MemberPanel.tsx", () => ({
  MemberPanel: () => null,
  MemberPanelToggle: () => null,
}));
vi.mock("../components/TypingBar.tsx", () => ({ TypingBar: () => null }));
vi.mock("../voice/LiveHint.tsx", () => ({ LiveHint: () => null }));
vi.mock("../ws/useLive.ts", () => ({ useTypingInput: () => ({}) }));

import "../index.css";
import { useSession } from "../auth/store.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { InvitePromptHost } from "../components/InviteDialog.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { useToasts } from "../components/toasts.ts";
import { dismissInvitePrompt } from "../servers/invitePrompt.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { Gateway } from "../ws/client.ts";
import { useRealtimeBridge } from "../ws/useRealtime.ts";
import { ChannelPage } from "./ChannelPage.tsx";

class Socket implements SocketLike {
  private listeners = new Map<
    string,
    Set<(event: { data?: string }) => void>
  >();
  send() {}
  close() {
    this.emit("close");
  }
  addEventListener(type: string, handler: (event: { data?: string }) => void) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(handler);
    this.listeners.set(type, listeners);
  }
  removeEventListener(
    type: string,
    handler: (event: { data?: string }) => void,
  ) {
    this.listeners.get(type)?.delete(handler);
  }
  emit(type: string, data?: string) {
    for (const handler of this.listeners.get(type) ?? []) handler({ data });
  }
  frame(data: unknown) {
    this.emit("message", JSON.stringify(data));
  }
}

const created_at = "2026-12-01T00:00:00Z";
const channel = (id: string): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
const server = (channels: string[]): ServerDetail => ({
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
  name: "Spieleabend",
  owner_id: "jonas",
  created_at,
  role: "member",
  permissions: ["send_messages"],
  member_permissions: ["send_messages"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: channels.map(channel),
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

let served: ServerDetail;
let socket: Socket;

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at,
      locale: "de",
    },
  });
  socket = new Socket();
  const gateway = new Gateway({ open: () => socket });
  gateway.start();
  socket.emit("open");
  wire.gateway = gateway;
  served = server(["allgemein", "zweiter", "weg"]);
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const path = new URL(String(input), location.href).pathname;
      const body =
        path === "/api/servers/s1"
          ? served
          : path === "/api/friends"
            ? { friends: [], incoming: [], outgoing: [] }
            : [];
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  wire.empty = false;
  dismissInvitePrompt();
  (wire.gateway as Gateway).stop();
  useToasts.setState({ toasts: [] });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

/** The workspace as the app mounts it: the bridge above the channel page. */
async function mount(channelId: string) {
  function Workspace() {
    const { serverId, channelId } = useParams({ strict: false });
    useRealtimeBridge(serverId, undefined, channelId);
    return (
      <>
        <Outlet />
        <InvitePromptHost />
      </>
    );
  }
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
    component: Workspace,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId",
          component: () => <p>Übersicht</p>,
        }),
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/c/$channelId",
          component: ChannelPage,
        }),
      ]),
    ]),
    history: createMemoryHistory({
      initialEntries: [`/s/s1/c/${channelId}`],
    }),
  });
  const client = new QueryClient();
  client.setQueryData(serverKeys.detail("lena", scopeGeneration(), "s1"), {
    ...served,
  });
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
      <Toasts />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText(`Kanal ${channelId}`)).toBeVisible();
  return { router, client };
}

describe("a channel that goes away while it is open", () => {
  it("says it was deleted and opens the first channel", async () => {
    const { router } = await mount("weg");

    served = server(["allgemein", "zweiter"]);
    socket.frame({
      op: "e",
      t: "e",
      s: "s1",
      n: 1,
      d: { k: "a", channel_deleted: "weg" },
    });

    await expect.element(page.getByText("Kanal allgemein")).toBeVisible();
    expect(router.state.location.pathname).toBe("/s/s1/c/allgemein");
    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Dieser Kanal wurde gelöscht.");
  });

  it("opens the first channel without a word when only access was lost", async () => {
    const { router } = await mount("weg");

    served = server(["allgemein", "zweiter"]);
    socket.frame({ op: "e", t: "e", s: "s1", n: 1, d: { k: "a" } });

    await expect.element(page.getByText("Kanal allgemein")).toBeVisible();
    expect(router.state.location.pathname).toBe("/s/s1/c/allgemein");
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("stays open when only the whiteboard was refused (GEL-284)", async () => {
    const { router } = await mount("zweiter");

    socket.frame({
      op: "err",
      e: "server_blocked",
      r: "whiteboard",
      s: "s1",
    });
    served = server(["allgemein", "zweiter"]);
    served.channels[1]!.topic = "Danach";
    socket.frame({ op: "e", t: "e", s: "s1", n: 1, d: { k: "a" } });

    await expect
      .element(page.getByTitle("Ganzes Thema anzeigen"))
      .toHaveTextContent("Danach");
    expect(router.state.location.pathname).toBe("/s/s1/c/zweiter");
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("says nothing to someone reading another channel", async () => {
    await mount("zweiter");

    served = server(["allgemein", "zweiter"]);
    socket.frame({
      op: "e",
      t: "e",
      s: "s1",
      n: 1,
      d: { k: "a", channel_deleted: "allgemein" },
    });

    await expect.element(page.getByText("Kanal zweiter")).toBeVisible();
    expect(useToasts.getState().toasts).toEqual([]);
  });
});

describe("a content warning (GEL-264)", () => {
  const marked = (
    content_warning: Channel["content_warning"],
    rest: Partial<ServerDetail> = {},
  ): ServerDetail => {
    const base = server(["allgemein", "zweiter"]);
    base.channels[1]!.content_warning = content_warning;
    return { ...base, channel_notices: ["zweiter"], ...rest };
  };
  const reload = () =>
    socket.frame({ op: "e", t: "e", s: "s1", n: 1, d: { k: "a" } });
  const posted = () =>
    vi
      .mocked(fetch)
      .mock.calls.filter(([, init]) => init?.method === "POST")
      .map(([path, init]) => [
        new URL(String(path), location.href).pathname,
        init?.body,
      ]);

  it("stands before a channel marked while it is open, until it is confirmed", async () => {
    await mount("zweiter");
    served = marked("spoiler");
    reload();
    const show = page.getByRole("button", { name: "Kanal anzeigen" });
    await expect.element(show).toBeVisible();
    await expect
      .element(page.getByRole("heading", { name: /Spoiler/ }))
      .toBeVisible();
    expect(page.getByText("Kanal zweiter").query()).toBeNull();

    served = marked("spoiler", { channel_notices: [] });
    await show.click();
    await expect.element(page.getByText("Kanal zweiter")).toBeVisible();
    expect(posted()).toEqual([
      [
        "/api/channels/zweiter/acknowledge",
        JSON.stringify({ content_warning: "spoiler" }),
      ],
    ]);
  });

  it("asks for the age before an 18+ channel, and leads back to the server", async () => {
    const { router } = await mount("zweiter");
    served = marked("adult");
    reload();
    await expect
      .element(page.getByRole("button", { name: "Ich bin 18 oder älter" }))
      .toBeVisible();
    await page.getByRole("link", { name: "Zurück" }).click();
    await expect.element(page.getByText("Übersicht")).toBeVisible();
    expect(router.state.location.pathname).toBe("/s/s1");
    expect(posted()).toEqual([]);
  });

  it("asks once for an 18+ server, before any of its channels", async () => {
    await mount("allgemein");
    served = marked(null, { adult: true, adult_notice: true });
    reload();
    const confirm = page.getByRole("button", { name: "Ich bin 18 oder älter" });
    await expect.element(confirm).toBeVisible();
    served = marked(null, { adult: true, adult_notice: false });
    await confirm.click();
    await expect.element(page.getByText("Kanal allgemein")).toBeVisible();
    expect(posted().map(([path]) => path)).toEqual([
      "/api/servers/s1/acknowledge",
    ]);
  });
});

describe("a channel's topic (GEL-186)", () => {
  const line = () => page.getByTitle("Ganzes Thema anzeigen");

  it("shows in the header and follows a change by someone else", async () => {
    await mount("zweiter");
    await expect.element(page.getByText("zweiter").first()).toBeVisible();
    expect(line().query()).toBeNull();

    served = server(["allgemein", "zweiter"]);
    served.channels[1]!.topic = "Was **ansteht**\nund wann";
    socket.frame({ op: "e", t: "e", s: "s1", n: 1, d: { k: "a" } });
    await expect.poll(() => line().query()?.textContent).toBe("Was ansteht");
    const details = page.getByRole("region", { name: "Thema" });
    expect(details.element().textContent).toContain("und wann");

    served = server(["allgemein", "zweiter"]);
    served.channels[1]!.topic = null;
    socket.frame({ op: "e", t: "e", s: "s1", n: 2, d: { k: "a" } });
    await expect.element(line()).not.toBeInTheDocument();
  });
});

// GEL-92: a text channel may let only some roles write.
describe("a text channel that lets only some roles write", () => {
  const lena = (role_ids: string[]) => ({
    user_id: "lena",
    name: "Lena",
    username: "lena",
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: created_at,
    deactivated: false,
    bot: false,
    role: "member" as const,
    role_ids,
  });
  const role = (id: string, name: string, position: number) => ({
    id,
    server_id: "s1",
    name,
    color: "blue" as const,
    color2: null,
    icon: null,
    permissions: [],
    position,
    hoist: false,
    mentionable: false,
    self_assignable: false,
    description: null,
    created_at,
  });
  const limitedTo = (
    send_role_ids: string[],
    own: string[],
    permissions: ServerDetail["permissions"] = [
      "send_messages",
      "add_reactions",
    ],
  ): ServerDetail => ({
    ...server([]),
    permissions,
    channels: [{ ...channel("allgemein"), send_limited: true, send_role_ids }],
    roles: [role("r-team", "Team", 1), role("r-mod", "Moderation", 0)],
    members: [lena(own)],
  });
  const field = () => page.getByRole("textbox", { name: "Nachricht" });

  it("tells a member without the roles who writes, and lets them react", async () => {
    served = limitedTo(["r-team", "r-mod"], []);
    const { client } = await mount("allgemein");
    await expect
      .element(page.getByText("Nur Moderation und Team können hier schreiben."))
      .toBeVisible();
    expect(field().query()).toBeNull();
    await expect
      .element(page.getByRole("button", { name: "Reagieren" }))
      .toBeVisible();

    // Given one of the roles: the field is theirs.
    client.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      limitedTo(["r-team", "r-mod"], ["r-team"]),
    );
    await expect.element(field()).toBeVisible();
  });

  it("names the administrators when no role is left", async () => {
    served = limitedTo([], []);
    await mount("allgemein");
    await expect
      .element(page.getByText("Nur Administratoren können hier schreiben."))
      .toBeVisible();
  });

  it("leaves the composer's own line to a member without send_messages", async () => {
    served = limitedTo(["r-mod"], [], ["add_reactions"]);
    await mount("allgemein");
    await expect.element(page.getByText("Ohne Grund")).toBeVisible();
  });

  // GEL-110: the owner looks at the channel as a role would, and sends
  // nothing from it.
  describe("in a role preview of the server", () => {
    afterEach(() => endPreview());
    const owned = (): ServerDetail => ({
      ...limitedTo(["r-mod"], []),
      owner_id: "lena",
      role: "owner",
      permissions: ["administrator"],
      member_permissions: ["view_channels", "send_messages", "add_reactions"],
    });

    it("shows the field a role writes in as off, and nothing to react with", async () => {
      served = owned();
      startPreview({ server: "s1", roles: ["r-mod"] });
      await mount("allgemein");
      await expect
        .element(page.getByText("Vorschau: Hier wird nichts gesendet."))
        .toBeVisible();
      expect(field().query()).toBeNull();
      expect(
        page.getByRole("button", { name: "Reagieren" }).query(),
      ).toBeNull();
      await expect
        .element(page.getByText("Zeilen nur ansehen, schreibt"))
        .toBeVisible();
    });

    it("says who writes where the role does not", async () => {
      served = owned();
      startPreview({ server: "s1", roles: [] });
      await mount("allgemein");
      await expect
        .element(page.getByText("Nur Moderation können hier schreiben."))
        .toBeVisible();
      // The rows change nothing either, the owner's own included.
      await expect
        .element(page.getByText("Zeilen nur ansehen", { exact: true }))
        .toBeVisible();

      // Ended: the owner writes again.
      endPreview();
      await expect.element(field()).toBeVisible();
      expect(page.getByText(/^Zeilen nur ansehen/).query()).toBeNull();
    });
  });
});

// GEL-113: a timeout holds back writing and reacting until it ends, and
// ends by itself, without the server being read again.
describe("a member with a timeout", () => {
  afterEach(() => vi.useRealTimers());
  const field = () => page.getByRole("textbox", { name: "Nachricht" });
  const react = () => page.getByRole("button", { name: "Reagieren" });

  it("says until when in place of the field, and gives it back at the end", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "Date"],
      shouldAdvanceTime: true,
    });
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "add_reactions"],
      timeout_until: new Date(2026, 11, 16, 18, 30).toISOString(),
    };
    await mount("allgemein");
    await expect
      .element(page.getByText("Du hast eine Auszeit bis 18:30 Uhr."))
      .toBeVisible();
    expect(field().query()).toBeNull();
    expect(react().query()).toBeNull();

    await vi.advanceTimersByTimeAsync(30 * 60_000);
    await expect.element(field()).toBeVisible();
    await expect.element(react()).toBeVisible();
    expect(page.getByText(/Auszeit/).query()).toBeNull();
  });
});

// GEL-157: a new member's waiting period holds back writing and reacting
// like a timeout, counts down by the clock and ends by itself.
describe("a new member who waits", () => {
  afterEach(() => vi.useRealTimers());
  const field = () => page.getByRole("textbox", { name: "Nachricht" });
  const react = () => page.getByRole("button", { name: "Reagieren" });

  it("says how long in place of the field, and gives it back at the end", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "Date"],
      shouldAdvanceTime: true,
    });
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "add_reactions"],
      waiting_until: new Date(2026, 11, 16, 18, 5).toISOString(),
    };
    await mount("allgemein");
    await expect
      .element(page.getByText("Du kannst in 5 Minuten schreiben."))
      .toBeVisible();
    expect(field().query()).toBeNull();
    expect(react().query()).toBeNull();

    await vi.advanceTimersByTimeAsync(60_000);
    await expect
      .element(page.getByText("Du kannst in 4 Minuten schreiben."))
      .toBeVisible();

    await vi.advanceTimersByTimeAsync(4 * 60_000);
    await expect.element(field()).toBeVisible();
    await expect.element(react()).toBeVisible();
    expect(page.getByText(/Du kannst in/).query()).toBeNull();
  });
});

// GEL-160: rules not accepted yet hold back writing and reacting.
it("says to accept the rules in place of the field until the member did", async () => {
  const field = () => page.getByRole("textbox", { name: "Nachricht" });
  const react = () => page.getByRole("button", { name: "Reagieren" });
  served = {
    ...server(["allgemein"]),
    permissions: ["send_messages", "add_reactions"],
    needs_rules: true,
  };
  const { client } = await mount("allgemein");
  await expect
    .element(page.getByText("Akzeptiere die Regeln, um mitzumachen."))
    .toBeVisible();
  expect(field().query()).toBeNull();
  expect(react().query()).toBeNull();

  client.setQueryData(serverKeys.detail("lena", scopeGeneration(), "s1"), {
    ...served,
    needs_rules: false,
  });
  await expect.element(field()).toBeVisible();
  await expect.element(react()).toBeVisible();
});

// GEL-103: the start says whom a limited channel is for and offers the
// next step.
describe("the start of a channel", () => {
  const person = (user_id: string, name: string) => ({
    user_id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: created_at,
    deactivated: false,
    bot: false,
    role: user_id === "jonas" ? ("owner" as const) : ("member" as const),
    role_ids: [],
  });
  const role = (id: string, name: string, position: number) => ({
    id,
    server_id: "s1",
    name,
    color: "blue" as const,
    color2: null,
    icon: null,
    permissions: [],
    position,
    hoist: false,
    mentionable: false,
    self_assignable: false,
    description: null,
    created_at,
  });
  const start = () => page.getByRole("region", { name: "Anfang" });

  it("says whom a limited channel is for, and nothing for an open one", async () => {
    served = {
      ...server(["offen"]),
      channels: [
        { ...channel("planung"), limited: true, role_ids: ["r-mod"] },
        { ...channel("geheim"), limited: true },
        channel("offen"),
      ],
      roles: [role("r-mod", "Moderation", 0)],
      members: [person("jonas", "Jonas"), person("lena", "Lena")],
    };
    const { router } = await mount("planung");
    await expect
      .element(start())
      .toHaveTextContent("Dieser Kanal ist für Moderation.");

    await router.navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: "s1", channelId: "geheim" },
    });
    await expect
      .element(start())
      .toHaveTextContent("Dieser Kanal ist nur für den Inhaber.");

    await router.navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: "s1", channelId: "offen" },
    });
    await expect.element(page.getByText("Kanal offen")).toBeVisible();
    expect(start().element().textContent).toBe("");
  });

  it("opens the channel's edit dialog for who manages channels", async () => {
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "manage_channels"],
      members: [person("jonas", "Jonas"), person("lena", "Lena")],
    };
    await mount("allgemein");
    await start().getByRole("button", { name: "Kanal bearbeiten" }).click();
    const dialog = page.getByRole("dialog", { name: "Kanal bearbeiten" });
    await expect.element(dialog).toBeVisible();
    await expect
      .element(dialog.getByRole("textbox", { name: "Name" }))
      .toHaveValue("allgemein");
  });

  it("offers no edit without manage_channels", async () => {
    await mount("allgemein");
    expect(
      start().getByRole("button", { name: "Kanal bearbeiten" }).query(),
    ).toBeNull();
  });

  it("opens the invite dialog in an empty channel of a server with nobody else", async () => {
    wire.empty = true;
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "create_invites"],
      members: [person("lena", "Lena")],
    };
    await mount("allgemein");
    await start().getByRole("button", { name: "Leute einladen" }).click();
    await expect
      .element(page.getByRole("dialog", { name: "Zu Spieleabend einladen" }))
      .toBeVisible();
  });

  it("offers no invite once someone else joined", async () => {
    wire.empty = true;
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "create_invites"],
      members: [person("jonas", "Jonas"), person("lena", "Lena")],
    };
    await mount("allgemein");
    expect(
      start().getByRole("button", { name: "Leute einladen" }).query(),
    ).toBeNull();
  });
});

describe("a DM peer's new profile (pf)", () => {
  it("reaches the cached server through the bridge", async () => {
    served = {
      ...server(["allgemein"]),
      members: [
        {
          user_id: "bea",
          name: "Bea",
          username: "bea",
          avatar_url: null,
          nickname: null,
          server_avatar_url: null,
          joined_at: created_at,
          deactivated: false,
          bot: false,
          role: "member",
          role_ids: [],
        },
      ],
    };
    const { client } = await mount("allgemein");

    socket.frame({
      op: "pf",
      p: {
        user_id: "bea",
        name: "Bea Neu",
        username: "bea.neu",
        avatar_url: null,
        status_text: null,
        accent_color: null,
        avatar_decoration: null,
      },
    });

    await expect
      .poll(
        () =>
          client.getQueryData<ServerDetail>(
            serverKeys.detail("lena", scopeGeneration(), "s1"),
          )?.members[0],
      )
      .toMatchObject({ name: "Bea Neu", username: "bea.neu" });
  });
});

describe("„Konto sperren“ on a former member's message (GEL-121)", () => {
  const banAccount = () => page.getByRole("button", { name: "Konto sperren" });

  it("asks like a member ban and sends the single ban", async () => {
    served = {
      ...server(["allgemein"]),
      permissions: ["send_messages", "moderate_members"],
    };
    await mount("allgemein");
    await banAccount().click();
    const dialog = page.getByRole("alertdialog", { name: "Kai sperren?" });
    await dialog.getByRole("radio", { name: "Letzte 7 Tage" }).click();
    await dialog.getByRole("button", { name: "Sperren" }).click();

    await expect
      .element(page.getByRole("status"))
      .toHaveTextContent("Kai wurde gesperrt");
    const bans = vi
      .mocked(fetch)
      .mock.calls.filter(([input]) => String(input).endsWith("/s1/ban"))
      .map(([, init]) => JSON.parse(String(init?.body)) as unknown);
    expect(bans).toEqual([{ user_id: "kai", delete_messages_seconds: 604800 }]);
  });

  it("is not there without moderate_members", async () => {
    await mount("allgemein");
    expect(banAccount().query()).toBeNull();
  });

  // GEL-110: the owner looks as a moderating role would; a preview bans
  // nobody, as it holds no management flag.
  it("is not there in a role preview", async () => {
    served = {
      ...server(["allgemein"]),
      owner_id: "lena",
      role: "owner",
      permissions: ["administrator"],
      member_permissions: ["view_channels", "send_messages"],
      roles: [
        {
          id: "r-mod",
          server_id: "s1",
          name: "Moderation",
          color: "blue",
          color2: null,
          icon: null,
          permissions: ["moderate_members"],
          position: 0,
          hoist: false,
          mentionable: false,
          self_assignable: false,
          description: null,
          created_at,
        },
      ],
      members: [
        {
          user_id: "lena",
          name: "Lena",
          username: "lena",
          avatar_url: null,
          nickname: null,
          server_avatar_url: null,
          joined_at: created_at,
          deactivated: false,
          bot: false,
          role: "owner",
          role_ids: [],
        },
      ],
    };
    startPreview({ server: "s1", roles: ["r-mod"] });
    try {
      await mount("allgemein");
      await expect
        .element(page.getByText("Vorschau: Hier wird nichts gesendet."))
        .toBeVisible();
      expect(banAccount().query()).toBeNull();
    } finally {
      endPreview();
    }
  });
});
