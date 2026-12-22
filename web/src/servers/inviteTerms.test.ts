import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";

import {
  DEFAULT_INVITE_TERMS,
  inviteInput,
  ownLink,
  termsOf,
  termsSummary,
} from "./inviteTerms.ts";
import type { Invite } from "./types.ts";

describe("invite terms", () => {
  it("defaults to a week, any number of people", () => {
    expect(inviteInput(DEFAULT_INVITE_TERMS)).toEqual({
      expires_in_hours: 168,
    });
    expect(termsSummary(DEFAULT_INVITE_TERMS)).toBe(
      "gültig 7 Tage · unbegrenzt nutzbar",
    );
  });

  it("leaves out what has no limit", () => {
    expect(
      inviteInput({ expiry: "never", uses: "unlimited", roles: [] }),
    ).toEqual({});
    expect(inviteInput({ expiry: "1h", uses: "5", roles: [] })).toEqual({
      expires_in_hours: 1,
      max_uses: 5,
    });
    expect(termsSummary({ expiry: "never", uses: "1", roles: [] })).toBe(
      "unbegrenzt gültig · 1-mal nutzbar",
    );
    expect(termsSummary({ expiry: "24h", uses: "25", roles: [] })).toBe(
      "gültig 24 Stunden · 25-mal nutzbar",
    );
  });
});

describe("the roles a link gives (GEL-127)", () => {
  const giving = { ...DEFAULT_INVITE_TERMS, roles: ["r1", "r2"] };

  it("go into the request and the line under the link", () => {
    expect(inviteInput(giving)).toEqual({
      expires_in_hours: 168,
      role_ids: ["r1", "r2"],
    });
    expect(termsSummary(giving)).toBe(
      "gültig 7 Tage · unbegrenzt nutzbar · vergibt 2 Rollen",
    );
  });
});

describe("invite terms in English", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("sums them up", () => {
    setLocale("en", { persist: false });
    expect(termsSummary(DEFAULT_INVITE_TERMS)).toBe(
      "valid for 7 days · unlimited uses",
    );
    expect(termsSummary({ expiry: "never", uses: "1", roles: [] })).toBe(
      "never expires · 1 use",
    );
    expect(termsSummary({ expiry: "1h", uses: "25", roles: [] })).toBe(
      "valid for 1 hour · 25 uses",
    );
  });
});

describe("the terms of a link", () => {
  const CREATED = "2026-12-01T10:00:00.000Z";
  const link = (
    code: string,
    expires_at: string | null,
    max_uses: number | null,
    created_at = CREATED,
    role_ids?: string[],
  ): Invite => ({
    code,
    server_id: "s1",
    created_by: "u1",
    created_at,
    expires_at,
    max_uses,
    uses: 0,
    creator_name: "Lena",
    creator_avatar_url: null,
    role_ids,
  });

  it("reads the chips back from a link", () => {
    // The API sets `expires_at` from its own clock, `created_at` from the
    // database's: the lifetime is a few milliseconds off a whole hour.
    expect(termsOf(link("a", "2026-12-08T10:00:00.412Z", null))).toEqual({
      expiry: "7d",
      uses: "unlimited",
      roles: [],
    });
    expect(termsOf(link("b", null, 5))).toEqual({
      expiry: "never",
      uses: "5",
      roles: [],
    });
    expect(termsOf(link("c", "2026-12-01T11:00:00.000Z", 1))).toEqual({
      expiry: "1h",
      uses: "1",
      roles: [],
    });
  });

  it("knows no chips for other terms", () => {
    expect(termsOf(link("a", "2026-12-01T13:00:00.000Z", null))).toBeNull();
    expect(termsOf(link("b", null, 7))).toBeNull();
  });

  it("picks the newest own link with the chips' terms", () => {
    const dayLink = link(
      "day",
      "2026-12-02T12:00:00.000Z",
      null,
      "2026-12-01T12:00:00.000Z",
    );
    const weekNew = link(
      "weeknew",
      "2026-12-08T11:00:00.000Z",
      null,
      "2026-12-01T11:00:00.000Z",
    );
    const weekOld = link("weekold", "2026-12-08T10:00:00.000Z", null);
    const own = [dayLink, weekNew, weekOld];
    expect(ownLink(own, DEFAULT_INVITE_TERMS)).toBe(weekNew);
    expect(
      ownLink(own, { ...DEFAULT_INVITE_TERMS, expiry: "1h" }),
    ).toBeUndefined();
  });

  it("never takes a link with roles for one without, or with others (GEL-127)", () => {
    const week = (code: string, roles?: string[]) =>
      link(code, "2026-12-08T10:00:00.000Z", null, CREATED, roles);
    const both = week("both", ["r1", "r2"]);
    const one = week("one", ["r1"]);
    const none = week("none", []);
    const own = [both, one, none];
    const giving = (...roles: string[]) =>
      ownLink(own, { ...DEFAULT_INVITE_TERMS, roles });
    expect(giving()).toBe(none);
    expect(giving("r1")).toBe(one);
    expect(giving("r2", "r1")).toBe(both);
    expect(giving("r2")).toBeUndefined();
    // A v0.29 server names no roles (remove in v0.31).
    const old = week("old");
    expect(ownLink([both, old], DEFAULT_INVITE_TERMS)).toBe(old);
  });
});
