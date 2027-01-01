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

const wire = vi.hoisted(() => ({
  gateway: null as unknown,
  socket: null as unknown,
  /** Whether the pane's channel has no messages, for its start. */
  empty: false,
  /** Whether the pane reads its messages and says how that went. */
  reads: false,
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => wire.gateway,
}));
// The pane as far as the page decides it: whether the composer's field or
// a line why not shows (Composer.test.tsx draws the line), reacting, and
// what the channel's name offers and its start shows, and whether a
// former member's message offers "Konto sperren" (MessageRow tests the row).
vi.mock("../components/MessagePane.tsx", async () => {
  const { useContext } = await import("react");
  const { BanAuthor } = await import("../components/messagePaneContext.ts");
  const { useMessages } = await import("../messages/queries.ts");
  function Reads({ channelId }: { channelId: string }) {
    const { status } = useMessages(channelId, true);
    return <p>Verlauf {status}</p>;
  }
  return {
    MessagePane: (props: {
      channelId: string;
      title: ReactNode;
      about?: ReactNode;
      channelName: string;
      members: MentionMembers;
      canSend: boolean;
      readOnlyNote?: string;
      preview?: { writes: boolean };
      canReact: boolean;
      start?: (empty: boolean) => ReactNode;
      menu?: readonly MenuEntry[];
    }) => {
      const banAuthor = useContext(BanAuthor);
      return (
        <>
          <header>{props.title}</header>
          {props.menu?.map((entry) =>
            entry.kind === "item" ? (
              <button key={entry.label} type="button" onClick={entry.onSelect}>
                {entry.label}
              </button>
            ) : null,
          )}
          {props.about}
          {props.members.overdue ? <p>Mitgliederliste fehlt</p> : null}
          <p>Kanal {props.channelName}</p>
          {wire.reads ? <Reads channelId={props.channelId} /> : null}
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
import type { MentionMembers } from "../messages/mentions.ts";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { InvitePromptHost } from "../components/InviteDialog.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { useToasts } from "../components/toasts.ts";
import { dismissInvitePrompt } from "../servers/invitePrompt.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys, WHOLE_LIST_TIMEOUT_MS } from "../servers/queries.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { Gateway } from "../ws/client.ts";
import { useRealtimeBridge } from "../ws/useRealtime.ts";
import { ChannelPage } from "./ChannelPage.tsx";
import {
  fakeChannel,
  fakeMember,
  fakeRole,
  fakeServerDetail,
} from "../servers/fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";
import { TestSocket } from "../ws/socket.testing.ts";

const created_at = "2026-12-01T00:00:00Z";
const channel = (id: string): Channel => fakeChannel(id);
const server = (channels: string[]): ServerDetail =>
  fakeServerDetail({
    id: "s1",
    name: "Spieleabend",
    owner_id: "jonas",
    role: "member",
    permissions: ["send_messages"],
    member_permissions: ["send_messages"],
    channels: channels.map(channel),
  });

let served: ServerDetail;
let socket: TestSocket;

beforeEach(() => {
  signIn("lena", "Lena", { created_at });
  socket = new TestSocket();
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
      return Promise.resolve(Response.json(body));
    }),
  );
});

afterEach(() => {
  wire.empty = false;
  wire.reads = false;
  dismissInvitePrompt();
  (wire.gateway as Gateway).stop();
  useToasts.setState({ toasts: [] });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

/** The workspace as the app mounts it: the bridge above the channel page. */
async function mount(channelId: string) {
  const mounted = await open(channelId, (client) =>
    client.setQueryData(serverKeys.detail("lena", scopeGeneration(), "s1"), {
      ...served,
    }),
  );
  await expect.element(page.getByText(`Kanal ${channelId}`)).toBeVisible();
  return mounted;
}

/** The same with nothing known of the server, unless `fill` adds it. */
async function open(
  channelId: string,
  fill: (client: QueryClient) => void = () => {},
) {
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
  fill(client);
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
      <Toasts />
    </QueryClientProvider>,
  );
  return { router, client };
}

describe("a start at a channel, on a slow network", () => {
  const CHANNEL = "11111111-1111-4111-8111-111111111111";
  const messages = `/api/channels/${CHANNEL}/messages`;
  const asked = () =>
    vi
      .mocked(fetch)
      .mock.calls.map(
        ([input]) => new URL(String(input), location.href).pathname,
      );
  /** The server's detail comes only when the test sends it. */
  function holdServer(history: () => Response) {
    let send = () => {};
    const answer = vi.mocked(fetch).getMockImplementation()!;
    vi.mocked(fetch).mockImplementation((input, init) => {
      const { pathname } = new URL(String(input), location.href);
      if (pathname === "/api/servers/s1")
        return new Promise((resolve) => {
          send = () => resolve(Response.json(served));
        });
      if (pathname === messages) return Promise.resolve(history());
      if (pathname.startsWith("/api/posts/"))
        return Promise.resolve(refused("not_found", 404));
      return answer(input, init);
    });
    return () => send();
  }
  const refused = (code: string, status: number) =>
    Response.json({ error: code, message: code }, { status });

  it("asks for the messages beside the server, and once", async () => {
    served = server([CHANNEL]);
    const sendServer = holdServer(() =>
      Response.json({ messages: [], has_more: false }),
    );
    await open(CHANNEL);
    await expect.poll(asked).toContain(messages);
    expect(page.getByText(`Kanal ${CHANNEL}`).query()).toBeNull();
    sendServer();
    await expect.element(page.getByText(`Kanal ${CHANNEL}`)).toBeVisible();
    expect(asked().filter((path) => path === messages)).toHaveLength(1);
  });

  describe("whose messages cannot be read (GEL-1015)", () => {
    const reads = () => asked().filter((path) => path === messages).length;
    const outage = () => refused("unavailable", 503);
    /** The page's first connection, whose round reads at once. */
    function connect() {
      vi.spyOn(Math, "random").mockReturnValue(0);
      socket.emit("open");
      socket.frame({ op: "ok", s: "s1", c: CHANNEL, n: 2 });
    }
    beforeEach(() => {
      (wire.gateway as Gateway).stop();
      socket = new TestSocket();
      const gateway = new Gateway({ open: () => socket });
      gateway.start();
      wire.gateway = gateway;
      wire.reads = true;
      served = server([CHANNEL]);
    });
    afterEach(() => void vi.restoreAllMocks());

    it("leaves a failed read to the pane when it connects before it", async () => {
      const sendServer = holdServer(outage);
      const { client } = await open(CHANNEL);
      const history = () =>
        client.getQueryCache().findAll({
          predicate: ({ queryKey }) => queryKey[3] === "messages",
        })[0]?.state;
      await expect.poll(() => history()?.status).toBe("error");
      connect();
      // The round has been there once it marked the history.
      await expect.poll(() => history()?.isInvalidated).toBe(true);
      expect(reads()).toBe(1);
      sendServer();
      await expect.element(page.getByText("Verlauf error")).toBeVisible();
      expect(reads()).toBe(2);
    });

    it("recovers by itself when it connects after the pane's read failed", async () => {
      let answer = outage;
      const sendServer = holdServer(() => answer());
      await open(CHANNEL);
      await expect.poll(reads).toBe(1);
      sendServer();
      await expect.element(page.getByText("Verlauf error")).toBeVisible();
      answer = () => Response.json({ messages: [], has_more: false });
      connect();
      await expect.element(page.getByText("Verlauf success")).toBeVisible();
    });
  });

  it("opens the first channel when the messages are refused and the server lacks the channel", async () => {
    served = server(["allgemein"]);
    const sendServer = holdServer(() => refused("not_found", 404));
    const { router } = await open(CHANNEL);
    await expect.poll(asked).toContain(messages);
    sendServer();
    await expect.element(page.getByText("Kanal allgemein")).toBeVisible();
    expect(router.state.location.pathname).toBe("/s/s1/c/allgemein");
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("asks for no messages of an address that is no channel's id", async () => {
    const sendServer = holdServer(() => refused("not_found", 404));
    await open("allgemein");
    await expect.poll(asked).toContain("/api/servers/s1");
    sendServer();
    await expect.element(page.getByText("Kanal allgemein")).toBeVisible();
    expect(asked().filter((path) => path.endsWith("/messages"))).toEqual([]);
  });
});

describe("a very large server, whose member list takes long (GEL-1013)", () => {
  const CHANNEL = "11111111-1111-4111-8111-111111111111";
  const people = ["lena", "jonas"].map((id) => fakeMember(id, id));
  const whole = (kind: Channel["kind"] = "text"): ServerDetail => ({
    ...server([CHANNEL]),
    channels: [fakeChannel(CHANNEL, { kind })],
    permissions: ["send_messages", "moderate_members"],
    members: [...people, fakeMember("mia", "Mia")],
  });
  const asked = () =>
    vi
      .mocked(fetch)
      .mock.calls.map(([input]) => new URL(String(input), location.href))
      .filter(({ pathname }) => pathname === "/api/servers/s1")
      .map(({ search }) => search);
  /** `first` answers the page's own read, `served` the one for everybody,
   * once the test sends it. */
  function holdList(first: ServerDetail) {
    let send = () => {};
    const answer = vi.mocked(fetch).getMockImplementation()!;
    vi.mocked(fetch).mockImplementation((input, init) => {
      const { pathname, search } = new URL(String(input), location.href);
      if (pathname !== "/api/servers/s1") return answer(input, init);
      if (search) return Promise.resolve(Response.json(first));
      return new Promise((resolve) => {
        send = () => resolve(Response.json(served));
      });
    });
    return () => send();
  }
  const ban = page.getByRole("button", { name: "Konto sperren" });

  it("shows a text channel before it, and what needs everybody after it", async () => {
    served = whole();
    const sendList = holdList({
      ...served,
      members: people,
      members_left_out: true,
    });
    await open(CHANNEL);
    await expect.element(page.getByText(`Kanal ${CHANNEL}`)).toBeVisible();
    await expect.element(page.getByLabelText("Nachricht")).toBeVisible();
    // An author who is not in the list has not left the server.
    expect(ban.query()).toBeNull();
    await expect.poll(asked).toEqual([`?people_of=${CHANNEL}`, ""]);
    sendList();
    await expect.element(ban).toBeVisible();
  });

  it("stops waiting for everybody once their list has failed (GEL-1019)", async () => {
    served = whole();
    holdList({ ...served, members: people, members_left_out: true });
    const answer = vi.mocked(fetch).getMockImplementation()!;
    let fail = () => {};
    vi.mocked(fetch).mockImplementation((input, init) => {
      const { pathname, search } = new URL(String(input), location.href);
      if (pathname !== "/api/servers/s1" || search) return answer(input, init);
      return new Promise((_, reject) => {
        fail = () => reject(new TypeError("cut off"));
      });
    });
    const limit = vi.spyOn(AbortSignal, "timeout");
    await open(CHANNEL);
    await expect.poll(asked).toEqual([`?people_of=${CHANNEL}`, ""]);
    expect(limit).toHaveBeenCalledWith(WHOLE_LIST_TIMEOUT_MS);
    const missing = page.getByText("Mitgliederliste fehlt");
    expect(missing.query()).toBeNull();
    fail();
    await expect.element(missing).toBeVisible();
    await expect.element(page.getByLabelText("Nachricht")).toBeVisible();
  });

  it("waits for everybody with a forum", async () => {
    served = whole("forum");
    const sendList = holdList({
      ...served,
      members: people,
      members_left_out: true,
    });
    await open(CHANNEL);
    await expect.poll(asked).toContain("");
    expect(page.getByRole("heading", { name: CHANNEL }).query()).toBeNull();
    sendList();
    await expect
      .element(page.getByText(CHANNEL, { exact: true }).first())
      .toBeVisible();
  });

  it("reads the server as before when the first answer fails", async () => {
    served = whole();
    const sendList = holdList(served);
    const answer = vi.mocked(fetch).getMockImplementation()!;
    vi.mocked(fetch).mockImplementation((input, init) =>
      String(input).includes("people_of")
        ? Promise.resolve(Response.json({ error: "internal" }, { status: 500 }))
        : answer(input, init),
    );
    await open(CHANNEL);
    await expect.poll(asked).toContain("");
    sendList();
    await expect.element(ban).toBeVisible();
  });

  it("asks once where the first answer has everybody", async () => {
    served = whole();
    holdList(served);
    await open(CHANNEL);
    await expect.element(ban).toBeVisible();
    expect(asked()).toEqual([`?people_of=${CHANNEL}`]);
  });
});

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
    const details = page.getByRole("region", { name: "Kanalthema" });
    expect(details.element().textContent).toContain("und wann");

    served = server(["allgemein", "zweiter"]);
    served.channels[1]!.topic = null;
    socket.frame({ op: "e", t: "e", s: "s1", n: 2, d: { k: "a" } });
    await expect.element(line()).not.toBeInTheDocument();
  });
});

// GEL-92: a text channel may let only some roles write.
describe("a text channel that lets only some roles write", () => {
  const lena = (role_ids: string[]) => fakeMember("lena", "Lena", { role_ids });
  const role = (id: string, name: string, position: number) =>
    fakeRole(id, name, { position });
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

// GEL-103: the start says what the channel is about and offers the next
// step.
describe("the start of a channel", () => {
  const person = (user_id: string, name: string) =>
    fakeMember(user_id, name, {
      role: user_id === "jonas" ? ("owner" as const) : ("member" as const),
    });
  const start = () => page.getByRole("region", { name: "Anfang" });

  it("says what the channel is about, and nothing without a topic", async () => {
    served = {
      ...server(["offen"]),
      channels: [
        { ...channel("planung"), topic: "Wer bringt was mit?" },
        channel("offen"),
      ],
    };
    const { router } = await mount("planung");
    await expect.element(start()).toHaveTextContent("Wer bringt was mit?");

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
    await page.getByRole("button", { name: "Kanal bearbeiten" }).click();
    const dialog = page.getByRole("dialog", { name: "Kanal bearbeiten" });
    await expect.element(dialog).toBeVisible();
    await expect
      .element(dialog.getByRole("textbox", { name: "Name" }))
      .toHaveValue("allgemein");
  });

  it("offers no edit without manage_channels", async () => {
    await mount("allgemein");
    expect(
      page.getByRole("button", { name: "Kanal bearbeiten" }).query(),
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
      members: [fakeMember("bea", "Bea")],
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
      .toHaveTextContent("Kai gesperrt");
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
        fakeRole("r-mod", "Moderation", {
          permissions: ["moderate_members"],
          position: 0,
        }),
      ],
      members: [fakeMember("lena", "Lena", { role: "owner" })],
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
