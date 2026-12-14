import { describe, expect, it } from "vitest";

import type { Permission } from "../servers/types.ts";
import { voicePolicy } from "./voicePolicy.ts";

const member = (...permissions: Permission[]) => ({
  role: "member" as const,
  permissions,
});

describe("voice policy (GEL-84)", () => {
  it("lets a member with every voice flag speak, show the camera and choose", () => {
    const all = member("join_voice", "speak", "camera", "voice_activity");
    expect(voicePolicy(all, "activity")).toEqual({
      speak: true,
      camera: true,
      voiceActivity: true,
      input: "activity",
    });
    expect(voicePolicy(all, "ptt").input).toBe("ptt");
  });

  it("lets a member without speak or camera only listen and watch", () => {
    const listener = member("join_voice", "voice_activity");
    expect(voicePolicy(listener, "activity")).toMatchObject({
      speak: false,
      camera: false,
    });
  });

  it("holds push-to-talk without voice_activity, whatever the user chose", () => {
    const ptt = member("join_voice", "speak");
    expect(voicePolicy(ptt, "activity")).toMatchObject({
      voiceActivity: false,
      input: "ptt",
    });
    expect(voicePolicy(ptt, "ptt").input).toBe("ptt");
  });

  it("lets the owner do everything", () => {
    expect(voicePolicy({ role: "owner", permissions: [] }, "activity")).toEqual(
      { speak: true, camera: true, voiceActivity: true, input: "activity" },
    );
  });

  it("allows everything for a server not read yet, which refuses itself", () => {
    expect(voicePolicy(undefined, "activity")).toEqual({
      speak: true,
      camera: true,
      voiceActivity: true,
      input: "activity",
    });
  });
});
