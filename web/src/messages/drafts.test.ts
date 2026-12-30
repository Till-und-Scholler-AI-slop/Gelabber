import { beforeEach, afterEach, describe, expect, it, vi } from "vitest";
import {
  bindDraftAccount,
  DRAFT_MAX_AGE_MS,
  hasDraft,
  loadDraft,
  saveDraft,
} from "./drafts.ts";
import {
  forgetAccountHere,
  keepAccountsHere,
  noteAccountInUse,
  rememberAccountHere,
} from "../auth/accountsHere.ts";
import { stubLocalStorage } from "../storage.testing.ts";

const stamped = (text: string, at = Date.now()) => JSON.stringify({ text, at });

let stored: Record<string, string>;
beforeEach(() => {
  stored = stubLocalStorage();
  bindDraftAccount(null);
});
afterEach(() => {
  bindDraftAccount(null);
  vi.unstubAllGlobals();
});

describe("account and chat scoped drafts", () => {
  it("keeps text and the original file across navigation, without serializing the file", () => {
    bindDraftAccount("a");
    const file = new File(["original bytes"], "report.txt", {
      type: "text/plain",
    });
    saveDraft("a", "one", { text: "draft", files: [file] });
    saveDraft("a", "two", { text: "another", files: [] });
    expect(loadDraft("a", "one")).toEqual({ text: "draft", files: [file] });
    expect(loadDraft("a", "two").text).toBe("another");
    expect(
      Object.values(stored)
        .map((value) => JSON.parse(value).text)
        .sort(),
    ).toEqual(["another", "draft"]);
  });
  it("restores a stored text draft only for the session's account", () => {
    stored["gelabber:chat-draft:a:reload"] = stamped("restored");
    stored["gelabber:chat-draft:b:reload"] = stamped("foreign");
    bindDraftAccount("a");
    expect(loadDraft("a", "reload")).toEqual({ text: "restored", files: [] });
    expect(loadDraft("b", "reload").text).toBe("");
  });
  it("releases files and storage on logout and on a different account", () => {
    bindDraftAccount("a");
    saveDraft("a", "one", {
      text: "private",
      files: [new File(["a"], "a.txt")],
    });
    bindDraftAccount("b");
    expect(loadDraft("a", "one")).toEqual({ text: "", files: [] });
    saveDraft("b", "one", { text: "next", files: [] });
    bindDraftAccount(null);
    expect(loadDraft("b", "one")).toEqual({ text: "", files: [] });
    expect(Object.keys(stored)).toEqual([]);
  });
  it("drops the drafts of a session that ended elsewhere, though the account was listed here", () => {
    noteAccountInUse("a");
    bindDraftAccount("a");
    // The account menu asked who is signed in: also the one in use.
    keepAccountsHere(["a", "b"]);
    saveDraft("a", "one", { text: "club news", files: [] });
    saveDraft("b", "one", { text: "personal", files: [] });
    bindDraftAccount(null);
    expect(Object.keys(stored)).not.toContain("gelabber:chat-draft:a:one");
    // The other one still waits signed in.
    expect(loadDraft("b", "one").text).toBe("personal");
  });

  it("keeps the drafts of an account that waits signed in here (GEL-281)", () => {
    bindDraftAccount("a");
    saveDraft("a", "one", { text: "club news", files: [] });
    rememberAccountHere("a");
    bindDraftAccount("b");
    saveDraft("b", "one", { text: "personal", files: [] });
    rememberAccountHere("b");
    bindDraftAccount("a");
    expect(loadDraft("a", "one").text).toBe("club news");
    // Signing out of b alone drops b's drafts, not a's.
    forgetAccountHere("b");
    bindDraftAccount(null);
    expect(loadDraft("b", "one").text).toBe("");
    expect(Object.keys(stored).sort()).toEqual([
      "gelabber:accounts-here",
      "gelabber:chat-draft:a:one",
    ]);
    forgetAccountHere(null);
    bindDraftAccount(null);
    expect(Object.keys(stored)).toEqual([]);
  });
  it("owns image preview URLs through navigation and releases them on replacement/logout", () => {
    bindDraftAccount("a");
    const create = vi
      .spyOn(URL, "createObjectURL")
      .mockReturnValue("blob:draft");
    const revoke = vi
      .spyOn(URL, "revokeObjectURL")
      .mockImplementation(() => {});
    const file = new File(["image"], "image.png", { type: "image/png" });
    saveDraft("a", "image", { text: "caption", files: [file] });
    loadDraft("a", "image");
    saveDraft("a", "image", { text: "changed caption", files: [file] });
    expect(create).toHaveBeenCalledTimes(1);
    expect(revoke).not.toHaveBeenCalled();
    saveDraft("a", "image", {
      text: "two",
      files: [file, new File(["doc"], "doc.pdf", { type: "application/pdf" })],
    });
    expect(create).toHaveBeenCalledTimes(1);
    bindDraftAccount(null);
    expect(revoke).toHaveBeenCalledWith("blob:draft");
    create.mockRestore();
    revoke.mockRestore();
  });
  it("clears the submitted draft without dropping another channel", () => {
    bindDraftAccount("a");
    saveDraft("a", "one", { text: "send", files: [] });
    saveDraft("a", "two", { text: "keep", files: [] });
    saveDraft("a", "one", { text: "", files: [] });
    expect(loadDraft("a", "one").text).toBe("");
    expect(loadDraft("a", "two").text).toBe("keep");
  });
  it("preserves memory drafts when browser storage is unavailable", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("disabled");
      },
      setItem: () => {
        throw new Error("quota");
      },
      removeItem: () => {
        throw new Error("disabled");
      },
    });
    saveDraft("a", "one", { text: "still here", files: [] });
    expect(loadDraft("a", "one").text).toBe("still here");
  });
  it("drops stored drafts after a week", () => {
    const old = Date.now() - DRAFT_MAX_AGE_MS - 1000;
    stored["gelabber:chat-draft:a:old"] = stamped("stale", old);
    stored["gelabber:chat-draft:a:young"] = stamped("fresh", Date.now() - 1000);
    stored["gelabber:chat-draft:a:broken"] = "{not json";
    bindDraftAccount("a");
    expect(Object.keys(stored)).toEqual(["gelabber:chat-draft:a:young"]);
    stored["gelabber:chat-draft:a:later"] = stamped("stale", old);
    expect(loadDraft("a", "later").text).toBe("");
    expect(stored["gelabber:chat-draft:a:later"]).toBeUndefined();
  });
  // GEL-342: a reply started yesterday is still a reply today.
  it("stores what the draft answers with its text, for its channel only", () => {
    bindDraftAccount("a");
    const reply = {
      original: {
        id: "m1",
        deleted: false,
        author: { id: "bea", name: "Bea" },
        excerpt: "Wer kommt mit?",
      },
      notify: false,
    };
    saveDraft("a", "one", { text: "ich", files: [], reply });
    saveDraft("a", "two", { text: "anderes", files: [] });
    saveDraft("a", "wordless", { text: "", files: [], reply });
    expect(loadDraft("a", "wordless").reply).toEqual(reply);

    const kept = { ...stored };
    bindDraftAccount(null);
    Object.assign(stored, kept);
    bindDraftAccount("a");
    expect(loadDraft("a", "one")).toMatchObject({
      text: "ich",
      reply: {
        original: { id: "m1", author: { id: "bea", name: "Bea" } },
        notify: false,
        unchecked: true,
      },
    });
    expect(loadDraft("a", "two").reply).toBeUndefined();
    expect(loadDraft("a", "wordless").reply).toBeUndefined();
    // Another's words do not belong in this browser's storage.
    expect(JSON.stringify(kept)).not.toContain("Wer kommt mit?");
  });
  // GEL-351: "Antworten" and the reply bar save the same draft.
  it("keeps the GIF when the reply beside it ends", () => {
    const gif = {
      slug: "katze",
      query: "",
      gif: {
        provider: "klipy",
        slug: "katze",
        title: "Katze",
        width: 200,
        height: 150,
        url: "https://static.klipy.com/katze.gif",
        still: null,
      },
    };
    const reply = {
      original: {
        id: "m1",
        author: { id: "bea", name: "Bea" },
        deleted: false,
      },
      notify: true,
    };
    bindDraftAccount("a");
    saveDraft("a", "one", { text: "", files: [], gif, reply });
    const draft = loadDraft("a", "one");
    saveDraft("a", "one", { ...draft, reply: undefined });
    expect(loadDraft("a", "one").gif).toEqual(gif);
    expect(hasDraft("a", "one")).toBe(true);
  });

  it("loads a draft whose reply is damaged as a normal message", () => {
    const damaged = { text: "ich", at: Date.now(), reply: { id: "m1" } };
    stored["gelabber:chat-draft:a:one"] = JSON.stringify(damaged);
    bindDraftAccount("a");
    expect(loadDraft("a", "one")).toEqual({ text: "ich", files: [] });
  });
  it("counts the week from the last change, not from the last look", () => {
    const at = Date.now() - 1000;
    const reply = { id: "m1", author: { id: "bea", name: "Bea" } };
    stored["gelabber:chat-draft:a:one"] = JSON.stringify({
      text: "ich",
      reply: { ...reply, notify: true },
      at,
    });
    bindDraftAccount("a");
    const draft = loadDraft("a", "one");
    const time = () =>
      (
        JSON.parse(stored["gelabber:chat-draft:a:one"]!) as {
          at: number;
        }
      ).at;
    saveDraft("a", "one", {
      ...draft,
      reply: { original: { ...reply, deleted: false }, notify: true },
    });
    expect(time()).toBe(at);
    saveDraft("a", "one", { ...draft, text: "ich auch" });
    expect(time()).toBeGreaterThan(at);
  });
  it("says which conversations have a draft", () => {
    bindDraftAccount("a");
    stored["gelabber:chat-draft:a:stored"] = stamped("from yesterday");
    saveDraft("a", "typed", { text: "hallo", files: [] });
    saveDraft("a", "file", { text: "", files: [new File(["x"], "x.txt")] });
    saveDraft("a", "blank", { text: "   ", files: [] });
    expect(hasDraft("a", "stored")).toBe(true);
    expect(hasDraft("a", "typed")).toBe(true);
    expect(hasDraft("a", "file")).toBe(true);
    expect(hasDraft("a", "blank")).toBe(false);
    expect(hasDraft("a", "none")).toBe(false);
    expect(hasDraft("", "typed")).toBe(false);
  });
});
