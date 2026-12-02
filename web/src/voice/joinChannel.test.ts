import { beforeEach, describe, expect, it, vi } from "vitest";

const session = vi.hoisted(() => ({ joinVoice: vi.fn() }));
vi.mock("./session.ts", () => session);

import { canJoinVoice, joinChannel } from "./joinChannel.ts";

beforeEach(() => session.joinVoice.mockClear());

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
});
