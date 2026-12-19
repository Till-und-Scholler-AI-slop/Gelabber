import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { nextScopeGeneration } from "../auth/scope.ts";
import type { Message } from "../messages/types.ts";

import {
  clearEditDrafts,
  editLast,
  lastEditable,
  openEdit,
  resetEditDrafts,
  saveEdit,
  setEditDraft,
  takeEditFocus,
  useEditDrafts,
} from "./editDrafts.ts";

const draftOf = (id: string) => useEditDrafts.getState().byMessage[id]?.text;

describe("edit drafts", () => {
  afterEach(() => useEditDrafts.setState({ byMessage: {} }));

  // A row scrolled out of the virtual list unmounts; the edit must not go
  // with it.
  it("keeps an open edit apart from the row", () => {
    setEditDraft("c1", "m1", "halb geschrieben");
    expect(draftOf("m1")).toBe("halb geschrieben");
    setEditDraft("c1", "m1", "halb geschrieben, jetzt fertig");
    expect(draftOf("m1")).toBe("halb geschrieben, jetzt fertig");
  });

  it("closes an edit", () => {
    setEditDraft("c1", "m1", "text");
    setEditDraft("c1", "m1", null);
    expect(draftOf("m1")).toBeUndefined();
  });

  it("drops only the closed conversation's edits", () => {
    setEditDraft("c1", "m1", "eins");
    setEditDraft("c2", "m2", "zwei");
    clearEditDrafts("c1");
    expect(draftOf("m1")).toBeUndefined();
    expect(draftOf("m2")).toBe("zwei");
  });

  // Account switch: what one account typed must not open for the next.
  it("drops every open edit on reset", () => {
    setEditDraft("c1", "m1", "eins");
    setEditDraft("c2", "m2", "zwei");
    resetEditDrafts();
    expect(useEditDrafts.getState().byMessage).toEqual({});
  });
});

describe("editing from outside the row", () => {
  afterEach(() => useEditDrafts.setState({ byMessage: {}, focus: null }));

  const message = (
    id: string,
    author: string,
    content: string,
    more: Partial<Message> = {},
  ): Message => ({
    id,
    channel_id: "c1",
    author: { id: author, name: author, avatar_url: null },
    content,
    created_at: "2026-11-20T12:00:00Z",
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    ...more,
  });
  const theirs = message("m2", "u2", "fremd");
  const bea = "0197f1c2-3a4b-7c5d-8e6f-0123456789ab";
  const members = [{ id: bea, name: "Bea" }];

  it("finds the newest own message that can be edited", () => {
    const gif = {
      provider: "klipy",
      slug: "hallo",
      title: "Hallo",
      width: 200,
      height: 100,
      url: "https://example.org/hallo.webp",
      still: null,
    };
    const items = [
      message("m1", "u1", "alt"),
      theirs,
      message("m3", "u1", "", { gif }),
      message("tmp:9", "u1", "unterwegs"),
    ];
    expect(lastEditable(items, "u1")?.id).toBe("m1");
    const withText = message("m5", "u1", "Schau mal", { gif });
    expect(lastEditable([...items, withText], "u1")?.id).toBe("m5");
    const withFile = message("m4", "u1", "", {
      attachments: [
        { id: "a1", filename: "plan.txt", content_type: "text/plain", size: 4 },
      ],
    });
    expect(lastEditable([...items, withFile], "u1")?.id).toBe("m4");
    const poll = message("m6", "u1", "Pizza?", {
      poll: {
        answers: [],
        multiple: false,
        voters: 0,
        ends_at: "2026-12-20T10:00:00Z",
        ended_at: null,
      },
    });
    const line = message("m7", "u1", "Beendet", {
      system: { kind: "poll_ended", params: {} },
    });
    expect(lastEditable([...items, poll, line], "u1")?.id).toBe("m1");
    const forward = {
      ...items[0]!,
      id: "m9",
      forward: { created_at: "2026-09-13T00:00:00Z" },
    };
    expect(lastEditable([...items, forward], "u1")?.id).toBe("m1");
    const voice = message("m8", "u1", "", {
      attachments: [
        {
          id: "a2",
          filename: "Sprachnachricht.webm",
          content_type: "audio/webm",
          size: 4,
          voice: { duration_ms: 1_000, waveform: "" },
        },
      ],
    });
    expect(lastEditable([...items, voice], "u1")?.id).toBe("m1");
    expect(lastEditable(items, undefined)).toBeUndefined();
    expect(lastEditable([theirs], "u1")).toBeUndefined();
  });

  it("opens an edit and hands its editor the keyboard once", () => {
    openEdit("c1", "m1", "alt");
    expect(draftOf("m1")).toBe("alt");
    expect(takeEditFocus("m2")).toBe(false);
    expect(takeEditFocus("m1")).toBe(true);
    expect(takeEditFocus("m1")).toBe(false);
  });

  // ↑ a second time must not throw away what was typed.
  it("keeps the text of an edit that is already open", () => {
    setEditDraft("c1", "m1", "alt, getippt");
    openEdit("c1", "m1", "alt");
    expect(draftOf("m1")).toBe("alt, getippt");
    expect(takeEditFocus("m1")).toBe(true);
  });

  it("forgets the keyboard request with the conversation and the account", () => {
    openEdit("c1", "m1", "a");
    clearEditDrafts("c1");
    expect(takeEditFocus("m1")).toBe(false);
    openEdit("c1", "m1", "a");
    resetEditDrafts();
    expect(takeEditFocus("m1")).toBe(false);
  });

  it("opens the last own message with its mentions readable", () => {
    const items = [theirs, message("m5", "u1", `Hallo <@${bea}>`)];
    expect(editLast("c1", items, "u1", members)).toBe("m5");
    expect(draftOf("m5")).toBe("Hallo @Bea");
    resetEditDrafts();
    expect(editLast("c1", [theirs], "u1", members)).toBeNull();
    expect(useEditDrafts.getState().byMessage).toEqual({});
  });
});

describe("saving edits", () => {
  // One edit mutation serves every row; TanStack hands a call's own
  // onError only to the latest call.
  it("tells each row about its own failed save", async () => {
    let rejectFirst: (error: Error) => void = () => {};
    const first = new Promise((_, reject) => (rejectFirst = reject));
    const observer = new MutationObserver(new QueryClient(), {
      mutationFn: ({ id }: { id: string; content: string }) =>
        id === "a" ? first : Promise.resolve(),
    });
    const edit = { mutateAsync: observer.mutate.bind(observer) };
    const failedA = vi.fn();
    const failedB = vi.fn();
    saveEdit(edit, "a")("neu a", failedA);
    saveEdit(edit, "b")("neu b", failedB);
    rejectFirst(new Error("abgelehnt"));
    await vi.waitFor(() => expect(failedA).toHaveBeenCalledOnce());
    expect(failedB).not.toHaveBeenCalled();
  });

  // The account changed while the save was in flight: reopening the editor
  // would hand the old account's text to the next one.
  it("does not reopen an edit that failed after an account switch", async () => {
    let reject: (error: Error) => void = () => {};
    const pending = new Promise((_, rejectWith) => (reject = rejectWith));
    const failed = vi.fn();
    const settled = vi.fn();
    saveEdit({ mutateAsync: () => pending.finally(settled) }, "a")(
      "geheim",
      failed,
    );
    nextScopeGeneration();
    reject(new Error("abgelehnt"));
    await vi.waitFor(() => expect(settled).toHaveBeenCalledOnce());
    await Promise.resolve();
    expect(failed).not.toHaveBeenCalled();
  });
});
