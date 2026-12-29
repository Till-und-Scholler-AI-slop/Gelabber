// A server with the forum "hilfe" for browser tests: the real channel page in
// a router, over a REST API in memory and a gateway on a fake socket.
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
import { vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { useToasts } from "../components/toasts.ts";
import { useReadBridge, type ReadState } from "../messages/readState.ts";
import type { Attachment, Message } from "../messages/types.ts";
import { useUnreadIndicators } from "../messages/unreadIndicators.ts";
import { useBadge } from "../messages/useBadge.ts";
import { ChannelPage } from "../pages/ChannelPage.tsx";
import { CommunityOverview } from "../pages/CommunityOverview.tsx";
import { serverKeys } from "../servers/queries.ts";
import type { Channel, Member, ServerDetail } from "../servers/types.ts";
import { getGateway, resetGatewayForTests } from "../ws/client.ts";
import { useRealtimeBridge } from "../ws/useRealtime.ts";
import { useForumBridge } from "./queries.ts";
import { listPlaces, rememberPostSort, usePostFilters } from "./sort.ts";
import type { NewPost, PostCard } from "./types.ts";
import {
  fakeChannel,
  fakeMember,
  fakeServerDetail,
} from "../servers/fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";
import { TestSocket } from "../ws/socket.testing.ts";

export const ME = "lena";
const DAY = Date.parse("2026-12-01T12:00:00Z");
const day = (n: number) => new Date(DAY + n * 86_400_000).toISOString();

export const member = (id: string, name: string): Member =>
  fakeMember(id, name, { username: id, joined_at: day(0) });

const channel = (id: string, patch: Partial<Channel>): Channel =>
  fakeChannel(id, { created_at: day(0), ...patch });

/** A post whose last activity was on day `n`. */
export const card = (
  id: string,
  n: number,
  patch: Partial<PostCard> = {},
): PostCard => ({
  id,
  server_id: "s1",
  forum_id: "hilfe",
  title: id,
  author: { id: "tom", name: "Tom", avatar_url: null },
  created_at: day(n),
  last_activity_at: day(n),
  first_message_id: `${id}-1`,
  excerpt: `Text von ${id}`,
  files: 0,
  tag_ids: [],
  reply_count: 0,
  pinned: false,
  closed: false,
  following: false,
  unread_count: 0,
  ...patch,
});

/** A message of Tom's. */
export const message = (patch: Partial<Message>): Message => ({
  id: "m1",
  channel_id: "allgemein",
  author: { id: "tom", name: "Tom", avatar_url: null },
  content: "",
  created_at: day(0),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  ...patch,
});

/** A file of a post in the media channel. */
export const file = (
  id: string,
  content_type: string,
  patch: Partial<Attachment> = {},
): Attachment => ({
  id,
  filename: `${id}.${content_type.split("/")[1]}`,
  content_type,
  size: 2048,
  ...patch,
});

/** A post of the media channel whose first message has `media`. */
export const shot = (
  id: string,
  n: number,
  media: Attachment[],
  patch: Partial<PostCard> = {},
) =>
  card(id, n, {
    forum_id: "galerie",
    excerpt: null,
    files: media.length,
    media,
    ...patch,
  });

/** The unread row of a followed post. */
export const followed = (post: PostCard, unread: number): ReadState => ({
  channel_id: post.id,
  server_id: "s1",
  read_message_id: null,
  read_at: null,
  read_order: 1,
  membership_at: day(0),
  latest_order: 1 + unread,
  unread_count: unread,
  mention_count: unread,
  level: "all",
  muted: false,
  muted_until: null,
  suppress_everyone: false,
  content_hidden: false,
  forum_id: post.forum_id,
  title: post.title,
  following: true,
});

/** The frame that says a member of the server deleted their account. */
export const accountDeleted = (id: string) => ({
  op: "e",
  t: "d",
  s: "s1",
  n: 1,
  i: id,
  d: { k: "x" },
});

/** Without Tailwind's utilities, as in tests, it covers the page. */
const HIDDEN_PANEL =
  "dialog.member-panel-drawer[open] { display: none !important }";

type Answer = { status: number; body?: unknown };
type Call = { method: string; path: string; search: URLSearchParams };

/** What the server holds; tests change it and send the frame that says so. */
export class World {
  server: ServerDetail = fakeServerDetail({
    id: "s1",
    name: "Runde",
    owner_id: "jonas",
    created_at: day(0),
    role: "member",
    permissions: ["send_messages", "send_files", "add_reactions"],
    member_permissions: ["send_messages"],
    channels: [
      channel("allgemein", {}),
      channel("hilfe", {
        kind: "forum",
        topic: "Eine Frage je Beitrag",
        tags: [
          { id: "technik", name: "Technik", emoji: "🎧" },
          { id: "regeln", name: "Regeln", emoji: null },
        ],
      }),
      channel("galerie", {
        kind: "media",
        tags: [{ id: "natur", name: "Natur", emoji: null }],
      }),
    ],
    members: [member(ME, "Lena"), member("tom", "Tom")],
  });
  posts: PostCard[] = [];
  rows: ReadState[] = [];
  pageSize = 25;
  /** Answers instead of the server while it returns something. */
  instead: (call: Call, body: unknown) => Answer | "lost" | undefined = () =>
    undefined;
  /** Holds an answer back until it resolves; what it says is decided before. */
  late: (call: Call) => Promise<void> | undefined = () => undefined;
  /** What was asked to change, in order. */
  readonly writes: { call: string; body: unknown }[] = [];
  /** What was read, in order. */
  readonly reads: string[] = [];
  private readonly socket = new TestSocket();
  private readonly byNonce = new Map<string, PostCard>();

  get forum(): Channel {
    return this.server.channels[1]!;
  }

  allow(...permissions: ServerDetail["permissions"]) {
    this.server.permissions = [...this.server.permissions, ...permissions];
  }

  /** Someone else changed the post. */
  change(id: string, patch: Partial<PostCard>) {
    this.posts = this.posts.map((post) =>
      post.id === id ? { ...post, ...patch } : post,
    );
    this.says({ op: "po", s: "s1", c: this.forumOf(id), p: id });
  }
  /** Someone else deleted the post. */
  drop(id: string) {
    const forum = this.forumOf(id);
    this.posts = this.posts.filter((post) => post.id !== id);
    this.says({ op: "po", s: "s1", c: forum, p: id, x: true });
  }
  private forumOf(id: string) {
    return this.posts.find((post) => post.id === id)?.forum_id;
  }
  /** Someone else deleted a tag of the forum; the client reads it again. */
  dropTag(id: string) {
    this.forum.tags = this.forum.tags?.filter((tag) => tag.id !== id);
    this.says({ op: "resync" });
  }
  says(frame: unknown) {
    this.socket.frame(frame);
  }

  private page(forum: string, { search }: Call): Answer {
    const tags = search.get("tags")?.split(",") ?? [];
    const key =
      search.get("sort") === "newest" ? "created_at" : "last_activity_at";
    const fitting = this.posts
      .filter(
        (post) =>
          post.forum_id === forum &&
          (forum !== "galerie" || post.media) &&
          (tags.length === 0 || post.tag_ids.some((id) => tags.includes(id))),
      )
      .toSorted((a, b) => b[key].localeCompare(a[key]));
    const rest = fitting.filter((post) => !post.pinned);
    const from = Number(search.get("before") ?? 0);
    const to = from + this.pageSize;
    return {
      status: 200,
      body: {
        pinned: from === 0 ? fitting.filter((post) => post.pinned) : [],
        posts: rest.slice(from, to),
        ...(rest.length > to && { next: String(to) }),
      },
    };
  }

  private publish(forum: string, input: NewPost): Answer {
    const made =
      this.byNonce.get(input.nonce) ??
      card(`post-${this.byNonce.size + 1}`, 20, {
        forum_id: forum,
        title: input.title,
        excerpt: input.content,
        tag_ids: input.tag_ids,
        author: { id: ME, name: "Lena", avatar_url: null },
        following: true,
      });
    if (!this.byNonce.has(input.nonce)) this.posts = [...this.posts, made];
    this.byNonce.set(input.nonce, made);
    return { status: 200, body: { ...made, dropped_mentions: [] } };
  }

  private post(id: string, { method }: Call, body: unknown): Answer {
    const post = this.posts.find((row) => row.id === id);
    if (!post)
      return {
        status: 404,
        body: { error: "not_found", message: "" },
      };
    if (method === "DELETE") {
      this.posts = this.posts.filter((row) => row !== post);
      return { status: 204 };
    }
    const next = { ...post, ...(method === "PATCH" ? (body as object) : {}) };
    this.posts = this.posts.map((row) => (row === post ? next : row));
    return { status: 200, body: next };
  }

  private messages(id: string): Message[] {
    const post = this.posts.find((row) => row.id === id);
    if (!post) return [];
    return [
      message({
        id: `${id}-1`,
        channel_id: id,
        author: post.author,
        content: post.excerpt ?? "",
        created_at: post.created_at,
        attachments: post.media ?? [],
      }),
    ];
  }

  private answer(call: Call, body: unknown): Answer {
    const [kind, id = "", part] = call.path.split("/").slice(2);
    if (kind === "servers" && id === "s1" && !part)
      return { status: 200, body: this.server };
    if (kind === "messages" && id === "unread")
      return { status: 200, body: this.rows };
    if (kind === "messages" && call.method === "PATCH") {
      const [message] = this.messages(id.replace(/-1$/, ""));
      return {
        status: 200,
        body: {
          ...message,
          ...(body as object),
          edited_at: day(21),
          revision: 2,
        },
      };
    }
    if (kind === "me" && id === "upload-quota")
      return {
        status: 200,
        body: {
          used: 0,
          limit: null,
          resets_at: day(22),
          file_max: 25 * 1024 * 1024,
          message_max: 100 * 1024 * 1024,
        },
      };
    if (kind === "friends")
      return { status: 200, body: { friends: [], incoming: [], outgoing: [] } };
    if (kind === "posts" && part === "follow") return { status: 204 };
    if (kind === "posts") return this.post(id, call, body);
    if (kind === "channels" && part === "posts")
      return call.method === "POST"
        ? this.publish(id, body as NewPost)
        : this.page(id, call);
    if (kind === "channels" && part === "messages")
      return {
        status: 200,
        body: { messages: this.messages(id), has_more: false },
      };
    return { status: 200, body: [] };
  }

  readonly fetch = (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), location.href);
    const method = init?.method ?? "GET";
    const call = { method, path: url.pathname, search: url.searchParams };
    const body: unknown =
      typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
    if (method === "GET") this.reads.push(url.pathname.replace("/api", ""));
    else if (!url.pathname.endsWith("/read"))
      this.writes.push({
        call: `${method} ${url.pathname.replace("/api", "")}`,
        body,
      });
    const answer = this.instead(call, body) ?? this.answer(call, body);
    if (answer === "lost") return Promise.reject(new TypeError("offline"));
    const response = new Response(
      answer.status === 204 ? null : JSON.stringify(answer.body),
      {
        status: answer.status,
        headers: { "Content-Type": "application/json" },
      },
    );
    return (this.late(call) ?? Promise.resolve()).then(() => response);
  };

  start() {
    signIn(ME, "Lena", { created_at: day(0) });
    vi.stubGlobal("fetch", vi.fn(this.fetch));
    // Only for the gateway: the test runner has a socket of its own.
    const RealSocket = globalThis.WebSocket;
    const { socket } = this;
    globalThis.WebSocket = function () {
      return socket;
    } as unknown as typeof WebSocket;
    getGateway().start();
    globalThis.WebSocket = RealSocket;
    socket.emit("open");
  }

  stop() {
    resetGatewayForTests();
    rememberPostSort("activity");
    usePostFilters.setState({}, true);
    listPlaces.clear();
    localStorage.clear();
    useToasts.setState({ toasts: [] });
    useSession.setState({ status: "unknown", user: null });
    vi.unstubAllGlobals();
  }

  /** Opens `/s/s1/c/{id}`, or the server's overview. */
  async open(id: string | null) {
    const { server } = this;
    await page.viewport(1280, 800);
    function Workspace() {
      const { serverId, channelId } = useParams({ strict: false });
      useRealtimeBridge(serverId, undefined, channelId);
      useForumBridge();
      useReadBridge();
      useUnreadIndicators();
      const badge = useBadge({ channelId: "hilfe" });
      return (
        <div style={{ height: "100vh", display: "flex" }}>
          <style>{HIDDEN_PANEL}</style>
          <output data-testid="forum-badge">{badge.count}</output>
          <Outlet />
        </div>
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
            component: () => <CommunityOverview server={server} />,
          }),
          createRoute({
            getParentRoute: () => workspace,
            path: "/s/$serverId/c/$channelId",
            component: ChannelPage,
          }),
        ]),
      ]),
      history: createMemoryHistory({
        initialEntries: [id === null ? "/s/s1" : `/s/s1/c/${id}`],
      }),
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    client.setQueryData(
      serverKeys.detail(ME, scopeGeneration(), "s1"),
      structuredClone(this.server),
    );
    await router.load();
    await render(
      <QueryClientProvider client={client}>
        <RouterProvider router={router as never} />
        <Toasts />
        <ConfirmHost />
      </QueryClientProvider>,
    );
    return { at: () => router.state.location.pathname.split("/").at(-1) };
  }
}
