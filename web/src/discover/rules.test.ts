import { describe, expect, it } from "vitest";

import {
  isJoinMode,
  listingAction,
  listingMenuActions,
  validateDescription,
  validateLanguage,
  validateMessage,
  validatePrompt,
  validateQuery,
  validateTag,
  validateTopic,
} from "./rules.ts";

describe("directory rules", () => {
  it("takes a server tag of 2 to 4 letters or digits, or none", () => {
    for (const tag of ["", "ab", "FILM", " 4K ", "äöü", "映画"])
      expect(validateTag(tag, ""), tag).toBeNull();
    expect(validateTag("FILM", "🎬")).toBeNull();
    expect(validateTag("", "🎬")).toBe("required");
    expect(validateTag("a", "")).toBe("too_short");
    expect(validateTag("Kinos", "")).toBe("too_long");
    for (const tag of ["a b", "a-b", "<b>", "🎬🎬"])
      expect(validateTag(tag, ""), tag).toBe("invalid");
  });

  it("requires a description only for a listed server", () => {
    expect(validateDescription("", true)).toBe("required");
    expect(validateDescription("   ", true)).toBe("required");
    expect(validateDescription("", false)).toBeNull();
    expect(validateDescription("  Filme am Freitag  ", true)).toBeNull();
  });

  it("keeps descriptions and messages to one line of 300 characters", () => {
    expect(validateDescription("x".repeat(300), true)).toBeNull();
    expect(validateDescription("x".repeat(301), true)).toBe("too_long");
    // Characters, not UTF-16 units.
    expect(validateDescription("🎬".repeat(300), true)).toBeNull();
    expect(validateDescription("eins\nzwei", true)).toBe("invalid");
    expect(validateDescription("tab\there", false)).toBe("invalid");
    expect(validateDescription("c1\u0085", false)).toBe("invalid");
    expect(validateMessage("", false)).toBeNull();
    expect(validateMessage("Hallo!", false)).toBeNull();
    expect(validateMessage("x".repeat(301), false)).toBe("too_long");
    expect(validateMessage("a\nb", false)).toBe("invalid");
  });

  it("wants a message where the server requires one (GEL-150)", () => {
    expect(validateMessage("   ", true)).toBe("required");
    expect(validateMessage("Hallo!", true)).toBeNull();
  });

  it("keeps the question to one line of 200 characters (GEL-150)", () => {
    expect(validatePrompt("")).toBeNull();
    expect(validatePrompt("x".repeat(200))).toBeNull();
    expect(validatePrompt("x".repeat(201))).toBe("too_long");
    expect(validatePrompt("a\nb")).toBe("invalid");
  });

  it("takes searches of up to 100 characters", () => {
    expect(validateQuery("")).toBeNull();
    expect(validateQuery("rust")).toBeNull();
    expect(validateQuery(` ${"x".repeat(100)} `)).toBeNull();
    expect(validateQuery("x".repeat(101))).toBe("too_long");
    expect(validateQuery("a\u0000b")).toBe("invalid");
  });

  it("knows only the languages the directory names", () => {
    const languages = [{ code: "de" }, { code: "en" }];
    expect(validateLanguage("de", languages)).toBeNull();
    expect(validateLanguage("fr", languages)).toBe("invalid");
    expect(validateLanguage(null, languages)).toBe("required");
    expect(validateLanguage("", languages)).toBe("required");
  });

  it("needs a topic from the list only while the server is listed", () => {
    expect(validateTopic("music", true)).toBeNull();
    expect(validateTopic("sports", true)).toBe("invalid");
    expect(validateTopic("", true)).toBe("required");
    expect(validateTopic("", false)).toBeNull();
  });

  it("knows the two join modes", () => {
    expect(isJoinMode("open")).toBe(true);
    expect(isJoinMode("request")).toBe(true);
    expect(isJoinMode("closed")).toBe(false);
  });

  it("picks the button a row offers", () => {
    const row = (
      member: boolean,
      join_mode: "open" | "request",
      request: "pending" | "declined" | null,
    ) => listingAction({ member, join_mode, request });
    expect(row(true, "request", null)).toBe("open");
    expect(row(true, "open", null)).toBe("open");
    expect(row(false, "open", null)).toBe("join");
    expect(row(false, "open", "pending")).toBe("join");
    expect(row(false, "request", null)).toBe("request");
    expect(row(false, "request", "pending")).toBe("requested");
    expect(row(false, "request", "declined")).toBe("declined");
  });

  it("offers to withdraw only a waiting request, and a report always", () => {
    expect(listingMenuActions({ request: null })).toEqual(["report"]);
    expect(listingMenuActions({ request: "declined" })).toEqual(["report"]);
    expect(listingMenuActions({ request: "pending" })).toEqual([
      "report",
      "withdraw",
    ]);
  });
});
