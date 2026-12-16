import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
vi.mock("./session.ts", () => session);

import { useSession } from "../auth/session.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { useToasts } from "../components/toasts.ts";
import { queryClient } from "../queryClient.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys } from "../servers/queries.ts";
import {
  canJoinVoice,
  joinCall,
  joinChannel,
  retryCall,
} from "./joinChannel.ts";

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
