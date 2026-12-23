import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
const api = vi.hoisted(() => ({
  answerCall: vi.fn<(id: string, accept: boolean) => Promise<boolean>>(),
}));
vi.mock("./session.ts", () => session);
vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  answerCall: api.answerCall,
}));

import { useSession } from "../auth/session.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { ApiError } from "../api/client.ts";
import { blockKeys } from "../blocks/queries.ts";
import { useConfirm, type ConfirmAnswer } from "../components/confirm.ts";
import { useToasts } from "../components/toasts.ts";
import { dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Permission, ServerDetail } from "../servers/types.ts";
import {
  acceptCall,
  canJoinVoice,
  joinCall,
  joinChannel,
  retryCall,
} from "./joinChannel.ts";
import { applyVoiceJoin, applyVoiceLeave, resetVoiceRoster } from "./roster.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

beforeEach(() => session.joinVoice.mockClear());
afterEach(() => endPreview());

const sofa = { id: "sofa", name: "Sofa" };
const server = (
  role: "owner" | "member",
  permissions: ("join_voice" | "send_messages")[],
) => ({ id: "s1", role, permissions });

/** A server whose page the account had open, with nothing before its calls. */
const opened = (id: string) =>
  queryClient.setQueryData(serverKeys.detail("lena", scopeGeneration(), id), {
    ...server("member", ["join_voice"]),
    id,
    channels: [],
  });

describe("joining a voice channel", () => {
  it("joins the channel by its name for who may", () => {
    for (const membership of [
      server("member", ["join_voice"]),
      server("owner", []),
    ]) {
      session.joinVoice.mockClear();
      expect(canJoinVoice(membership)).toBe(true);
      expect(joinChannel(membership, sofa)).toBe(true);
      expect(session.joinVoice.mock.calls).toEqual([
        [{ serverId: "s1", channelId: "sofa", channelName: "Sofa" }],
      ]);
    }
  });

  it("does nothing without the permission", () => {
    const member = server("member", ["send_messages"]);
    expect(canJoinVoice(member)).toBe(false);
    expect(canJoinVoice(undefined)).toBe(false);
    expect(joinChannel(member, sofa)).toBe(false);
    expect(session.joinVoice).not.toHaveBeenCalled();
  });

  // GEL-110: a role preview joins nothing, from any place that offers it.
  it("joins nothing while the server is previewed as a role", () => {
    const owner = server("owner", []);
    startPreview({ server: "s1", roles: [] });
    expect(canJoinVoice(owner)).toBe(false);
    expect(joinChannel(owner, sofa)).toBe(false);
    joinCall({ serverId: "s1", channelId: "sofa", channelName: "Sofa" });
    expect(session.joinVoice).not.toHaveBeenCalled();

    // Another server's preview stops nothing here.
    startPreview({ server: "s2", roles: [] });
    expect(joinChannel(owner, sofa)).toBe(true);
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
  });

  // The call bar's "Erneut versuchen": the user's own call, which a
  // preview leaves as it is.
  it("tries the own call again while its server is previewed", () => {
    startPreview({ server: "s1", roles: [] });
    retryCall({ serverId: "s1", channelId: "sofa", channelName: "Sofa" });
    expect(session.joinVoice.mock.calls).toEqual([
      [{ serverId: "s1", channelId: "sofa", channelName: "Sofa" }],
    ]);
  });
});

// GEL-113: a timeout keeps the user out of the server's calls until it ends.
describe("joining during a timeout", () => {
  afterEach(() => {
    vi.useRealTimers();
    queryClient.clear();
    useToasts.setState({ toasts: [] });
    useSession.setState({ status: "unknown", user: null });
  });

  it("says until when instead of joining, and joins once it ended", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    const membership = server("member", ["join_voice"]);
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      {
        ...membership,
        channels: [],
        timeout_until: new Date(2026, 11, 16, 18, 30).toISOString(),
      },
    );

    joinChannel(membership, sofa);
    joinCall({ serverId: "s1", channelId: "sofa", channelName: "Sofa" });
    expect(session.joinVoice).not.toHaveBeenCalled();
    // Said once: the same toast is not stacked.
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      "Du hast eine Auszeit bis 18:30 Uhr.",
    ]);

    vi.setSystemTime(new Date(2026, 11, 16, 18, 30));
    joinChannel(membership, sofa);
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
  });

  // GEL-157: a new member's waiting period keeps them out the same way.
  it("says how long a new member still waits instead of joining", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    const membership = server("member", ["join_voice"]);
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      {
        ...membership,
        channels: [],
        waiting_until: new Date(2026, 11, 16, 18, 10).toISOString(),
      },
    );

    joinChannel(membership, sofa);
    expect(session.joinVoice).not.toHaveBeenCalled();
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      "Du kannst in 10 Minuten schreiben.",
    ]);

    vi.setSystemTime(new Date(2026, 11, 16, 18, 10));
    joinChannel(membership, sofa);
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
  });
});

// GEL-264: the notice of a marked channel or an 18+ server comes before the
// call as it comes before the page.
describe("joining behind a content warning", () => {
  const membership = server("member", ["join_voice"]);
  const calls: string[] = [];

  beforeEach(() => {
    calls.length = 0;
    vi.stubGlobal("fetch", async (path: RequestInfo | URL) => {
      calls.push(String(path));
      return new Response(null, { status: 204 });
    });
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    setQueryScope("lena", scopeGeneration());
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      {
        ...membership,
        adult: true,
        adult_notice: true,
        channels: [{ ...sofa, content_warning: "spoiler" }],
        channel_notices: ["sofa"],
      },
    );
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    queryClient.clear();
    setQueryScope(null, scopeGeneration());
    useConfirm.setState({ pending: null });
    useSession.setState({ status: "unknown", user: null });
  });

  const asked = async (title: string) => {
    await vi.waitFor(() =>
      expect(useConfirm.getState().pending?.title).toBe(title),
    );
    const { pending, answer } = useConfirm.getState();
    return (yes: boolean) => answer(pending!.id, yes);
  };

  it("confirms the server's, then the channel's, then joins", async () => {
    joinChannel(membership, sofa);
    (await asked("Diese Inhalte sind nur für Erwachsene"))(true);
    (await asked("Dieser Kanal enthält Spoiler"))(true);
    await vi.waitFor(() => expect(session.joinVoice).toHaveBeenCalledOnce());
    expect(calls.map((path) => path.replace(/^.*\/api/, ""))).toEqual([
      "/servers/s1/acknowledge",
      "/channels/sofa/acknowledge",
    ]);
  });

  // A ring from a server this page has not opened.
  it("reads a server it does not know before it asks and joins", async () => {
    queryClient.removeQueries({
      queryKey: serverKeys.detail("lena", scopeGeneration(), "s1"),
    });
    const detail: ServerDetail = {
      id: "s1",
      name: "Runde",
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
      owner_id: "jonas",
      created_at: "2026-12-01T00:00:00Z",
      role: "member",
      permissions: ["join_voice"],
      member_permissions: ["join_voice"],
      blocked: false,
      timeout_until: null,
      waiting_until: null,
      joins_pause: null,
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
      welcome: null,
      directory_join_mode: null,
      forums: true,
      rules: null,
      categories: [],
      channels: [
        {
          ...sofa,
          server_id: "s1",
          category_id: null,
          kind: "voice",
          topic: null,
          created_at: "2026-12-01T00:00:00Z",
          limited: false,
          role_ids: [],
          user_limit: null,
          audio_quality: "standard",
          content_warning: "spoiler",
        },
      ],
      channel_notices: ["sofa"],
      members: [],
      roles: [],
      emoji: [],
    };
    vi.stubGlobal("fetch", async (path: RequestInfo | URL) =>
      String(path).endsWith("/acknowledge")
        ? new Response(null, { status: 204 })
        : Response.json(detail),
    );
    joinCall({ serverId: "s1", channelId: "sofa", channelName: "Sofa" });
    const answer = await asked("Dieser Kanal enthält Spoiler");
    expect(session.joinVoice).not.toHaveBeenCalled();
    answer(true);
    await vi.waitFor(() => expect(session.joinVoice).toHaveBeenCalledOnce());
  });

  it("says so instead of joining when that server cannot be read", async () => {
    queryClient.clear();
    vi.stubGlobal("fetch", async () =>
      Response.json({ error: "not_found" }, { status: 404 }),
    );
    joinCall({ serverId: "s1", channelId: "sofa", channelName: "Sofa" });
    await vi.waitFor(() =>
      expect(useToasts.getState().toasts[0]?.message).toContain(
        "Der Server konnte nicht geladen werden.",
      ),
    );
    expect(session.joinVoice).not.toHaveBeenCalled();
    useToasts.setState({ toasts: [] });
  });

  it("neither confirms nor joins when it is turned down", async () => {
    joinChannel(membership, sofa);
    (await asked("Diese Inhalte sind nur für Erwachsene"))(false);
    await vi.waitFor(() => expect(useConfirm.getState().pending).toBeNull());
    expect(calls).toEqual([]);
    expect(session.joinVoice).not.toHaveBeenCalled();
  });
});

// GEL-158: a full channel says so, and a running call stays where it is.
describe("joining a full channel", () => {
  const membership = server("member", ["join_voice"]);
  const opened = (
    permissions: Permission[] = ["join_voice"],
    user_limit: number | null = 2,
  ) =>
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      { ...membership, permissions, channels: [{ ...sofa, user_limit }] },
    );
  const toasts = () => useToasts.getState().toasts.map((t) => t.message);

  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    applyVoiceJoin("s1", "max", "sofa");
    applyVoiceJoin("s1", "mia", "sofa");
  });
  afterEach(() => {
    resetVoiceRoster();
    queryClient.clear();
    useToasts.setState({ toasts: [] });
    useSession.setState({ status: "unknown", user: null });
  });

  it("says that it is full instead of joining, until a place is free", () => {
    opened();
    joinChannel(membership, sofa);
    expect(session.joinVoice).not.toHaveBeenCalled();
    expect(toasts()).toEqual(["Dieser Kanal ist voll."]);

    applyVoiceLeave("s1", "mia");
    joinChannel(membership, sofa);
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
  });

  it("lets moderators in, and everyone without a limit", () => {
    opened(["join_voice", "moderate_members"]);
    joinChannel(membership, sofa);
    opened(["join_voice"], null);
    joinChannel(membership, sofa);
    expect(session.joinVoice).toHaveBeenCalledTimes(2);
    expect(toasts()).toEqual([]);
  });

  it("lets everyone into the AFK channel, full or not (GEL-198)", () => {
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), "s1"),
      {
        ...membership,
        permissions: ["join_voice"],
        afk_channel_id: sofa.id,
        channels: [{ ...sofa, user_limit: 2 }],
      },
    );
    joinChannel(membership, sofa);
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
  });

  it("keeps nobody out who is in it on another device", () => {
    opened();
    applyVoiceLeave("s1", "mia");
    applyVoiceJoin("s1", "lena", "sofa");
    joinChannel(membership, sofa);
    expect(toasts()).toEqual([]);
    expect(useConfirm.getState().pending?.title).toContain("Sofa");
    useConfirm.getState().answer(useConfirm.getState().pending!.id, false);
  });
});

// GEL-155: they will hear each other there, so the join asks first. Each
// test has a channel of its own: "Trotzdem beitreten" lasts as long as the
// page.
describe("joining a channel someone blocked is in", () => {
  const member = server("member", ["join_voice"]);
  const join = (id: string) => joinChannel(member, { id, name: id });
  const joined = () =>
    session.joinVoice.mock.calls.map(([input]) => input.channelId);
  const asked = () => useConfirm.getState().pending;
  /** Answers the open question, and lets the join go on from it. */
  const answer = async (choice: ConfirmAnswer) => {
    useConfirm.getState().answer(asked()!.id, choice);
    // The answer reaches the join through promises alone: a macrotask later
    // it has.
    await new Promise((resolve) => setTimeout(resolve, 0));
  };

  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    // As the sign-in does: the cache keeps nobody else's entries.
    setQueryScope("lena", scopeGeneration());
    opened("s1");
    queryClient.setQueryData(blockKeys.list("lena", scopeGeneration()), [
      { id: "max", name: "Max", avatar_url: null, created_at: "" },
    ]);
  });
  afterEach(() => {
    const open = asked();
    if (open) useConfirm.getState().answer(open.id, false);
    resetVoiceRoster();
    queryClient.clear();
    setQueryScope(null, scopeGeneration());
    useSession.setState({ status: "unknown", user: null });
  });

  it("asks without a name, and joins nowhere on cancel", async () => {
    applyVoiceJoin("s1", "max", "kino");
    join("kino");
    expect(asked()).toMatchObject({
      title: "Eine Person, die du blockiert hast, ist in diesem Kanal.",
      message: "Ihr werdet euch gegenseitig hören.",
      confirmLabel: "Trotzdem beitreten",
    });
    await answer(false);
    expect(joined()).toEqual([]);
    // A cancelled join asks again.
    join("kino");
    expect(asked()).not.toBeNull();
  });

  it("joins after the yes and asks no second time for that channel", async () => {
    applyVoiceJoin("s1", "max", "bar");
    join("bar");
    await answer(true);
    expect(joined()).toEqual(["bar"]);
    join("bar");
    expect(asked()).toBeNull();
    expect(joined()).toEqual(["bar", "bar"]);

    applyVoiceJoin("s1", "max", "garten");
    join("garten");
    expect(asked()).not.toBeNull();
  });

  it("asks on a watch and on another try of a lost call too", async () => {
    applyVoiceJoin("s1", "max", "studio");
    const done = vi.fn();
    const call = { serverId: "s1", channelId: "studio", channelName: "" };
    retryCall(call);
    expect(asked()).not.toBeNull();
    await answer(false);
    joinCall({ ...call, watch: ["max"], muted: true }, done);
    expect(done).not.toHaveBeenCalled();
    await answer(true);
    expect(session.joinVoice.mock.calls).toEqual([
      [{ ...call, watch: ["max"], muted: true }],
    ]);
    expect(done).toHaveBeenCalledTimes(1);
  });

  it("asks for nobody else, no other channel and no unread list", () => {
    applyVoiceJoin("s1", "mia", "dach");
    applyVoiceJoin("s1", "max", "keller");
    applyVoiceJoin("s2", "max", "dach");
    join("dach");
    expect(asked()).toBeNull();
    queryClient.removeQueries({
      queryKey: blockKeys.list("lena", scopeGeneration()),
    });
    join("keller");
    expect(asked()).toBeNull();
    expect(joined()).toEqual(["dach", "keller"]);
  });

  it("asks about the blocked person before the other device", async () => {
    applyVoiceJoin("s1", "max", "flur");
    applyVoiceJoin("s1", "lena", "sofa");
    join("flur");
    expect(asked()?.confirmLabel).toBe("Trotzdem beitreten");
    await answer(true);
    expect(joined()).toEqual([]);
    expect(asked()?.confirmLabel).toBe("Hierher holen");
    await answer(true);
    expect(session.joinVoice.mock.calls).toEqual([
      [
        {
          serverId: "s1",
          channelId: "flur",
          channelName: "flur",
          takeOver: true,
        },
      ],
    ]);
  });
});

// GEL-322: the call of a direct message or a group.
describe("a conversation's call", () => {
  const dm = (id: string) => ({
    serverId: id,
    channelId: id,
    channelName: "Mia",
  });
  const lounge = { serverId: "s1", channelId: "lounge", channelName: "Lounge" };
  const inCall = (call: typeof lounge) =>
    useVoice.setState({ ...IDLE_VOICE, status: "joined", ...call }, true);
  const asked = () => useConfirm.getState().pending;
  const answer = async (choice: ConfirmAnswer) => {
    useConfirm.getState().answer(asked()!.id, choice);
    await new Promise((resolve) => setTimeout(resolve, 0));
  };
  const joined = () =>
    session.joinVoice.mock.calls.map(([input]) => input.channelId);

  beforeEach(() => {
    api.answerCall.mockReset();
    useSession.setState({
      status: "authenticated",
      user: { id: "lena", name: "Lena" } as never,
    });
    setQueryScope("lena", scopeGeneration());
    opened("s1");
    queryClient.setQueryData(blockKeys.list("lena", scopeGeneration()), []);
  });
  afterEach(() => {
    const open = asked();
    if (open) useConfirm.getState().answer(open.id, false);
    useVoice.setState({ ...IDLE_VOICE }, true);
    useToasts.setState({ toasts: [] });
    resetVoiceRoster();
    queryClient.clear();
    setQueryScope(null, scopeGeneration());
    useSession.setState({ status: "unknown", user: null });
  });

  it.each([
    ["a voice channel for a conversation", lounge, dm("d1")],
    ["a conversation for a voice channel", { ...dm("d1") }, lounge],
    ["a conversation for another", { ...dm("d1") }, dm("d2")],
  ])("asks before it leaves %s", async (_, from, to) => {
    inCall(from);
    joinCall(to);
    expect(asked()).toMatchObject({
      title: "Anruf wechseln?",
      message: `Du verlässt damit den laufenden Anruf (${from.channelName}).`,
      confirmLabel: "Wechseln",
    });
    await answer(false);
    expect(joined()).toEqual([]);

    joinCall(to);
    await answer(true);
    expect(session.joinVoice.mock.calls).toEqual([[to]]);
  });

  it("asks nothing between voice channels, or without a running call", () => {
    joinCall({ ...dm("d1"), ring: true });
    expect(session.joinVoice.mock.calls).toEqual([
      [{ ...dm("d1"), ring: true }],
    ]);
    inCall(lounge);
    joinCall({ serverId: "s1", channelId: "bar", channelName: "Bar" });
    expect(asked()).toBeNull();
    expect(joined()).toEqual(["d1", "bar"]);
  });

  it("names the conversation the account is in on another device", async () => {
    queryClient.setQueryData<Conversation[]>(
      dmKeys.list("lena", scopeGeneration()),
      [
        {
          id: "d9",
          kind: "dm",
          callable: true,
          created_at: "",
          peer: { id: "mia", name: "Mia", avatar_url: null },
        },
      ],
    );
    applyVoiceJoin("d9", "lena", "d9");
    joinCall(dm("d1"));
    expect(asked()?.title).toBe(
      "Du bist auf einem anderen Gerät im Anruf: Mia.",
    );
    await answer(true);
    expect(session.joinVoice.mock.calls).toEqual([
      [{ ...dm("d1"), takeOver: true }],
    ]);
  });

  it("„Annehmen“ joins once the server knows the ring", async () => {
    api.answerCall.mockResolvedValue(true);
    const taken = vi.fn();
    acceptCall(dm("d1"), taken);
    expect(taken).toHaveBeenCalledOnce();
    expect(api.answerCall).toHaveBeenCalledExactlyOnceWith("d1", true);
    await vi.waitFor(() => expect(joined()).toEqual(["d1"]));
  });

  it("„Annehmen“ answers only after its question", async () => {
    api.answerCall.mockResolvedValue(true);
    inCall(lounge);
    const taken = vi.fn();
    acceptCall(dm("d1"), taken);
    await answer(false);
    expect(taken).not.toHaveBeenCalled();
    expect(api.answerCall).not.toHaveBeenCalled();

    acceptCall(dm("d1"), taken);
    await answer(true);
    expect(taken).toHaveBeenCalledOnce();
    expect(joined()).toEqual(["d1"]);
  });

  it("„Annehmen“ joins nothing once the ring is over, and says why it failed", async () => {
    api.answerCall.mockResolvedValue(false);
    acceptCall(dm("d1"), () => {});
    await api.answerCall.mock.results[0]!.value;
    expect(joined()).toEqual([]);

    api.answerCall.mockRejectedValue(new ApiError("blocked", 403, "blocked"));
    acceptCall(dm("d1"), () => {});
    await vi.waitFor(() => expect(useToasts.getState().toasts).toHaveLength(1));
    expect(joined()).toEqual([]);
  });
});
