import { afterEach, describe, expect, it, vi } from "vitest";

import { MENTION_HOLD_MS, TOAST_HOLD_MS } from "./notify.ts";
import {
  EVENT_START_HOLD_MS,
  RELEASE_MIN_MS,
  resetMessageToastsForTests,
  useMessageToasts,
} from "./toasts.ts";

const sample = {
  channelId: "c1",
  serverId: "srv",
  dm: false,
  channelLabel: "#allgemein",
  author: "Ada",
  preview: "hallo",
};

describe("message toast store", () => {
  afterEach(() => {
    vi.useRealTimers();
    resetMessageToastsForTests();
  });

  it("stacks a burst on the same channel and keeps a second channel separate", () => {
    vi.useFakeTimers();
    vi.setSystemTime(1_000);
    useMessageToasts.getState().push(sample);
    vi.setSystemTime(1_400);
    useMessageToasts.getState().push({ ...sample, preview: "nochmal" });
    useMessageToasts.getState().push({
      ...sample,
      channelId: "c2",
      channelLabel: "#voice",
      preview: "andere",
    });
    const toasts = useMessageToasts.getState().toasts;
    expect(toasts).toHaveLength(2);
    expect(toasts[0]?.count).toBe(2);
    expect(toasts[0]?.preview).toBe("nochmal");
    expect(toasts[1]?.channelId).toBe("c2");
  });

  // GEL-231: reactions to a message are news of their own, not one more
  // message of the conversation.
  it("keeps reactions apart from their conversation's messages", () => {
    vi.useFakeTimers();
    vi.setSystemTime(1_000);
    const reaction = {
      ...sample,
      author: "Ada hat mit 👍 auf deine Nachricht reagiert",
      about: { kind: "reaction" as const, message: "m1", by: "Ada" },
    };
    useMessageToasts.getState().push(sample);
    useMessageToasts.getState().push(reaction);
    useMessageToasts.getState().push({ ...sample, preview: "nochmal" });
    const toasts = useMessageToasts.getState().toasts;
    expect(toasts).toHaveLength(2);
    expect(toasts[0]).toMatchObject({ preview: "nochmal", count: 2 });
    expect(toasts[1]).toMatchObject({ about: { message: "m1" }, count: 1 });
    // Another message's reactions get a popup of their own.
    useMessageToasts
      .getState()
      .push({ ...reaction, about: { ...reaction.about, message: "m2" } });
    expect(useMessageToasts.getState().toasts).toHaveLength(3);
    // So does its reminder (GEL-120).
    useMessageToasts.getState().push({
      ...reaction,
      about: { ...reaction.about, kind: "reminder" },
    });
    expect(useMessageToasts.getState().toasts).toHaveLength(4);
  });

  it("keeps the start of an event for a minute (GEL-280)", () => {
    vi.useFakeTimers();
    useMessageToasts.getState().push({
      ...sample,
      event: { news: "started", channelId: "v1", voice: "Sofa" },
    });
    vi.advanceTimersByTime(EVENT_START_HOLD_MS - 1);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(useMessageToasts.getState().toasts).toHaveLength(0);
  });

  it("pauses while pointed at or focused, and resumes with time to read", () => {
    vi.useFakeTimers();
    useMessageToasts.getState().push(sample);
    const id = useMessageToasts.getState().toasts[0]!.id;
    vi.advanceTimersByTime(TOAST_HOLD_MS - 500);
    useMessageToasts.getState().hold(id, "hover");
    useMessageToasts.getState().hold(id, "focus");
    vi.advanceTimersByTime(TOAST_HOLD_MS * 3);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    useMessageToasts.getState().release(id, "hover");
    vi.advanceTimersByTime(TOAST_HOLD_MS);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    useMessageToasts.getState().release(id, "focus");
    vi.advanceTimersByTime(RELEASE_MIN_MS - 1);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(useMessageToasts.getState().toasts).toHaveLength(0);
  });

  // GEL-217: a mention is not missed as fast as any other message.
  it("keeps a popup that mentions me twice as long", () => {
    vi.useFakeTimers();
    useMessageToasts.getState().push(sample);
    useMessageToasts
      .getState()
      .push({ ...sample, channelId: "c2", mentioned: true });
    expect(MENTION_HOLD_MS).toBe(2 * TOAST_HOLD_MS);
    vi.advanceTimersByTime(TOAST_HOLD_MS);
    expect(useMessageToasts.getState().toasts.map((t) => t.channelId)).toEqual([
      "c2",
    ]);
    vi.advanceTimersByTime(MENTION_HOLD_MS - TOAST_HOLD_MS - 1);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(useMessageToasts.getState().toasts).toHaveLength(0);
  });

  it("counts a held toast's news from the full time once let go", () => {
    vi.useFakeTimers();
    useMessageToasts.getState().push(sample);
    const id = useMessageToasts.getState().toasts[0]!.id;
    useMessageToasts.getState().hold(id, "hover");
    useMessageToasts.getState().push({ ...sample, preview: "noch was" });
    expect(useMessageToasts.getState().toasts[0]?.count).toBe(2);
    useMessageToasts.getState().release(id, "hover");
    vi.advanceTimersByTime(TOAST_HOLD_MS - 1);
    expect(useMessageToasts.getState().toasts).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(useMessageToasts.getState().toasts).toHaveLength(0);
  });
});
