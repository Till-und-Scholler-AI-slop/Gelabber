// The Live notices beside the rail (GEL-173): the client subscribes every
// listed server and hears the voice frames of all of them; the rail's
// markers and the notices are both made from those. Mounted here as AppShell
// mounts them, on a gateway whose frames the test sends.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import type { User } from "../auth/types.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import type { SigEvent, Topic } from "../ws/protocol.ts";

const fixture = vi.hoisted(() => ({
  listeners: new Set<(event: unknown) => void>(),
  /** What the client subscribes now. */
  topics: [] as unknown[],
  notify: vi.fn(async () => "page" as const),
  sound: vi.fn(),
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link, without the router.
  Link: ({ to, params, ...rest }: Record<string, unknown>) => {
    delete rest.state;
    delete rest.replace;
    return (
      <a
        href="#rail"
        data-to={to as string}
        data-params={JSON.stringify(params ?? {})}
        {...rest}
      />
    );
  },
  useNavigate: () => () => undefined,
  // Wohnzimmer is open.
  useParams: () => ({ serverId: "s-wohn" }),
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => ({
    onSig: (listener: (event: unknown) => void) => {
      fixture.listeners.add(listener);
      return () => fixture.listeners.delete(listener);
    },
    onPresence: () => () => undefined,
    onTyping: () => () => undefined,
    onVoiceStatus: () => () => undefined,
    onLivePreview: () => () => undefined,
    onReady: () => () => undefined,
    onErr: () => () => undefined,
    setTopics: (topics: unknown[]) => {
      fixture.topics = topics;
    },
  }),
}));
// Chat events are not part of this.
vi.mock("../ws/useRealtime.ts", () => ({ useRealtimeBridge: () => undefined }));
vi.mock("../messages/readState.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/readState.ts")>()),
  useReadState: () => ({ data: [] }),
  useReadingChannel: () => null,
}));
vi.mock("../messages/notificationSettings.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationSettings.ts")
  >()),
  useNotificationSettings: () => undefined,
  useMuteClock: () => 0,
  useServerMuted: () => false,
}));
vi.mock("../messages/notificationPrivacy.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationPrivacy.ts")
  >()),
  useNotificationPrivacy: () => undefined,
}));
vi.mock("../components/navigationDrawer.ts", () => ({
  useNavigationDrawer: () => ({ open: false, keepOpen: undefined }),
}));
vi.mock("../components/RowMenu.tsx", () => ({
  NotificationRowMenu: () => null,
}));
vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  showMessageNotification: fixture.notify,
}));
vi.mock("./callSounds.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./callSounds.ts")>()),
  playLiveSound: fixture.sound,
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ServerList } from "../components/ServerRail.tsx";
import { useMessageToasts } from "../messages/toasts.ts";
import { serverKeys } from "../servers/queries.ts";
import { dmKeys } from "../dms/queries.ts";
import { useAuthenticatedSubscriptions } from "../ws/useGateway.ts";
import { resetVoiceRoster } from "./roster.ts";
import { useMediaSettings } from "./settings.ts";
import { useLiveNotices } from "./useLiveNotices.ts";

const created_at = "2026-11-23T00:00:00Z";
const server = (id: string, name: string): Server => ({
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
  id,
  name,
  owner_id: "ada",
  created_at,
  role: "member",
  permissions: ["join_voice"],
  member_permissions: ["join_voice"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
});
const detail = (
  of: Server,
  voice: [id: string, name: string],
): ServerDetail => ({
  ...of,
  categories: [],
  channels: [
    {
      id: voice[0],
      server_id: of.id,
      category_id: null,
      name: voice[1],
      kind: "voice",
      created_at,
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
      topic: null,
      content_warning: null,
    },
  ],
  members: ["Ada", "Bo"].map((name) => ({
    user_id: name.toLowerCase(),
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: created_at,
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
    status_text: null,
    accent_color: null,
    avatar_decoration: null,
  })),
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

const wohnzimmer = server("s-wohn", "Wohnzimmer");
const spieleabend = server("s-spiel", "Spieleabend");

/** One frame from the gateway, to everyone who listens. */
const send = (event: SigEvent) => {
  for (const listener of fixture.listeners) listener(event);
};
const sits = (
  serverId: string,
  userId: string,
  channelId: string,
): SigEvent => ({
  op: "sig",
  t: "r",
  s: serverId,
  snap: [{ u: userId, c: channelId }],
});
const goesLive = (
  serverId: string,
  userId: string,
  channelId: string,
): SigEvent => ({
  op: "sig",
  t: "p",
  s: serverId,
  c: channelId,
  u: userId,
  k: "s",
});

const marker = (name: string) =>
  document
    .querySelector(`a[aria-label="${name}"] [data-call]`)
    ?.getAttribute("data-call") ?? null;
const toasts = () =>
  useMessageToasts.getState().toasts.map((toast) => toast.preview);

/** What AppShell mounts of this: the subscriptions with the roster, the
 * notices, and the rail. */
function Shell() {
  useAuthenticatedSubscriptions();
  useLiveNotices();
  return (
    <ServerList servers={[wohnzimmer, spieleabend]} activeId={wohnzimmer.id} />
  );
}

let client: QueryClient;

beforeEach(() => {
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  for (const of of [
    detail(wohnzimmer, ["sofa", "Sofa"]),
    detail(spieleabend, ["kino", "Kino"]),
  ])
    client.setQueryData(serverKeys.detail("me", scopeGeneration(), of.id), of);
  client.setQueryData(serverKeys.list("me", scopeGeneration()), [
    wohnzimmer,
    spieleabend,
  ]);
  client.setQueryData(dmKeys.list("me", scopeGeneration()), []);
  useSession.setState({
    status: "authenticated",
    user: { id: "me", name: "Ich" } as User,
  });
  useMediaSettings.setState({ messageToasts: true, desktopNotify: true });
  useMessageToasts.setState({ toasts: [] });
  resetVoiceRoster();
  fixture.listeners.clear();
  fixture.topics = [];
  fixture.notify.mockClear();
  fixture.sound.mockClear();
  // A window in the background: a system notification is wanted.
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
});
afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.restoreAllMocks();
});

describe("a Live on a listed server", () => {
  it("marks the tile of a server that is neither open, remembered nor the call's, and is announced only on the open one", async () => {
    // Wohnzimmer is open, no call.
    await render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    // Both servers are subscribed: the rail follows Spieleabend too.
    await expect
      .poll(() => (fixture.topics as Topic[]).filter((topic) => !topic.c))
      .toEqual([{ s: wohnzimmer.id }, { s: spieleabend.id }]);
    expect(fixture.listeners.size).toBe(2);

    send(sits(spieleabend.id, "bo", "kino"));
    await expect.poll(() => marker("Spieleabend")).toBe("voice");
    send(goesLive(spieleabend.id, "bo", "kino"));
    await expect.poll(() => marker("Spieleabend")).toBe("live");

    // The open server's Live comes after it and is announced; the other
    // one's was not, and is not by now.
    send(sits(wohnzimmer.id, "ada", "sofa"));
    send(goesLive(wohnzimmer.id, "ada", "sofa"));
    await expect.poll(() => toasts()).toEqual(["Ada ist live in Sofa."]);
    await expect.poll(() => fixture.sound.mock.calls.length).toBe(1);
    expect(fixture.notify).toHaveBeenCalledTimes(1);
    expect(fixture.notify.mock.calls[0]).toMatchObject([
      { channelId: "sofa", path: "/s/s-wohn/c/sofa" },
      expect.any(Function),
    ]);
    expect(toasts()).toEqual(["Ada ist live in Sofa."]);
    expect(marker("Wohnzimmer")).toBe("live");
  });
});
