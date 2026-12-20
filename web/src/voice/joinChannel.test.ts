import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
vi.mock("./session.ts", () => session);

import { useSession } from "../auth/session.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { blockKeys } from "../blocks/queries.ts";
import { useConfirm, type ConfirmAnswer } from "../components/confirm.ts";
import { useToasts } from "../components/toasts.ts";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Permission } from "../servers/types.ts";
import {
  canJoinVoice,
  joinCall,
  joinChannel,
  retryCall,
} from "./joinChannel.ts";
import { applyVoiceJoin, applyVoiceLeave, resetVoiceRoster } from "./roster.ts";

beforeEach(() => session.joinVoice.mockClear());
afterEach(() => endPreview());

const sofa = { id: "sofa", name: "Sofa" };
const server = (
  role: "owner" | "member",
  permissions: ("join_voice" | "send_messages")[],
) => ({ id: "s1", role, permissions });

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
    queryClient.clear();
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
