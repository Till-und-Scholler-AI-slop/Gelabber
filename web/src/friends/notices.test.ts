// GEL-242: `fr` and `mr` say, in `n`, that a request came in or one of the
// account's own was accepted. Without `n` they only reload, as before.

import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import {
  attachRequestNotices,
  requestNotice,
  requestPath,
  requestText,
  type RequestNotice,
} from "./notices.ts";

const ada = { id: "ada", name: "Ada", username: "ada", avatar_url: null };

afterEach(() => setLocale("de", { persist: false }));

describe("the notice of a request frame", () => {
  it("reads who asked or accepted, and for a message request its DM", () => {
    expect(requestNotice({ op: "fr", n: { k: "incoming", u: ada } })).toEqual({
      kind: "friend",
      event: "incoming",
      user: ada,
    });
    expect(
      requestNotice({
        op: "mr",
        n: { k: "accepted", u: { ...ada, avatar_url: "/a.png" }, c: "dm-1" },
      }),
    ).toEqual({
      kind: "message",
      event: "accepted",
      user: { ...ada, avatar_url: "/a.png" },
      channelId: "dm-1",
    });
  });

  it("is none without `n`, and none for one that is malformed", () => {
    expect(requestNotice({ op: "fr" })).toBeNull();
    expect(requestNotice({ op: "mr" })).toBeNull();
    for (const n of [
      null,
      "incoming",
      { k: "declined", u: ada },
      { k: "incoming", u: { id: "ada" } },
      { k: "incoming", u: { ...ada, avatar_url: 7 } },
    ])
      expect(requestNotice({ op: "fr", n })).toBeNull();
    // A message request names its DM.
    expect(
      requestNotice({ op: "mr", n: { k: "incoming", u: ada } }),
    ).toBeNull();
  });

  it("leads where the server's push leads", () => {
    const friend = (event: "incoming" | "accepted"): RequestNotice => ({
      kind: "friend",
      event,
      user: ada,
    });
    const message = (event: "incoming" | "accepted"): RequestNotice => ({
      kind: "message",
      event,
      user: ada,
      channelId: "dm-1",
    });
    expect(requestPath(friend("incoming"))).toBe("/d/friends");
    expect(requestPath(friend("accepted"))).toBe("/d/friends");
    expect(requestPath(message("incoming"))).toBe("/d/requests");
    expect(requestPath(message("accepted"))).toBe("/d/dm-1");
    expect(requestText(friend("incoming"))).toBe(
      "Ada hat dir eine Freundschaftsanfrage geschickt",
    );
    expect(requestText(message("accepted"))).toBe(
      "Ada hat deine Nachrichtenanfrage angenommen",
    );
    setLocale("en", { persist: false });
    expect(requestText(friend("accepted"))).toBe(
      "Ada accepted your friend request",
    );
    expect(requestText(message("incoming"))).toBe(
      "Ada sent you a message request",
    );
  });

  it("is announced only when the frame carries it", () => {
    let deliver: (frame: AccountFrame) => void = () => {};
    const gateway = {
      onAccount: (listener: (frame: AccountFrame) => void) => {
        deliver = listener;
        return () => {};
      },
    };
    const announce = vi.fn();
    attachRequestNotices(gateway, announce);
    deliver({ op: "fr" });
    deliver({ op: "mr" });
    expect(announce).not.toHaveBeenCalled();
    deliver({ op: "fr", n: { k: "incoming", u: ada } });
    expect(announce).toHaveBeenCalledWith({
      kind: "friend",
      event: "incoming",
      user: ada,
    });
  });
});
