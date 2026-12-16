import { describe, expect, it } from "vitest";

import { ApiError } from "../api/client.ts";
import {
  addressMatches,
  deletionBody,
  deletionRefusal,
  transferBody,
  type DeletionDraft,
} from "./ownership.ts";

const EMAIL = "tom@example.test";
const owned = [{ id: "s1" }, { id: "s2" }];
const ready: DeletionDraft = {
  email: " TOM@example.test ",
  note: " Asked by mail ",
  decisions: {
    s1: { action: "transfer", to: "u2" },
    s2: { action: "delete" },
  },
};

describe("account deletion request", () => {
  it("names every server's fate once everything is said", () => {
    expect(deletionBody(EMAIL, owned, ready)).toEqual({
      email: "TOM@example.test",
      note: "Asked by mail",
      servers: [
        { id: "s1", action: "transfer", to: "u2" },
        { id: "s2", action: "delete" },
      ],
    });
    expect(deletionBody(EMAIL, [], { ...ready, decisions: {} })).toMatchObject({
      servers: [],
    });
  });

  it("waits for the address, a note, a decision and a member", () => {
    expect(deletionBody(EMAIL, owned, { ...ready, email: "ben@x.test" })).toBe(
      null,
    );
    expect(deletionBody(EMAIL, owned, { ...ready, note: "  " })).toBe(null);
    expect(
      deletionBody(EMAIL, owned, { ...ready, note: "x".repeat(501) }),
    ).toBe(null);
    expect(
      deletionBody(EMAIL, owned, {
        ...ready,
        decisions: { s1: { action: "delete" } },
      }),
    ).toBe(null);
    expect(
      deletionBody(EMAIL, owned, {
        ...ready,
        decisions: { ...ready.decisions, s1: { action: "transfer", to: null } },
      }),
    ).toBe(null);
  });

  it("leaves out decisions for servers the account no longer owns", () => {
    expect(deletionBody(EMAIL, [{ id: "s2" }], ready)?.servers).toEqual([
      { id: "s2", action: "delete" },
    ]);
  });

  it("compares the address as the API does", () => {
    expect(addressMatches("  Tom@Example.TEST ", EMAIL)).toBe(true);
    expect(addressMatches("tom@example.tes", EMAIL)).toBe(false);
  });

  it("tells which refusal asks for what", () => {
    expect(
      deletionRefusal(new ApiError("owns_servers", 409, "", {}, null, {})),
    ).toBe("servers");
    expect(
      deletionRefusal(
        new ApiError("validation_failed", 422, "", { servers: "not_member" }),
      ),
    ).toBe("member");
    expect(
      deletionRefusal(
        new ApiError("validation_failed", 422, "", { email: "wrong" }),
      ),
    ).toBe("email");
    expect(deletionRefusal(new Error("down"))).toBe("other");
  });
});

describe("server transfer request", () => {
  it("waits for a member and a note", () => {
    expect(transferBody("u2", " Tom asked ")).toEqual({
      user_id: "u2",
      note: "Tom asked",
    });
    expect(transferBody(null, "Tom asked")).toBe(null);
    expect(transferBody("u2", "")).toBe(null);
  });
});
