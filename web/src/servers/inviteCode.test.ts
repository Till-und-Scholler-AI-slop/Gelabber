import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";

import { inviteExpiry, inviteInputMessage, parseInvite } from "./inviteCode.ts";

const origin = "https://gelabber.example";
const code = "k7xm2pqrstuv";

describe("invite input", () => {
  it("takes a full link, a link without scheme, a path or the code", () => {
    expect(
      parseInvite(`https://gelabber.example/invite/${code}`, origin),
    ).toEqual({ code });
    expect(parseInvite(`gelabber.example/invite/${code}/`, origin)).toEqual({
      code,
    });
    expect(parseInvite(`/invite/${code}`, origin)).toEqual({ code });
    expect(parseInvite(`  ${code.toUpperCase()} `, origin)).toEqual({ code });
  });

  it("takes a template link, but reads a bare code as an invite (GEL-142)", () => {
    for (const link of [
      `https://gelabber.example/template/${code}`,
      `gelabber.example/template/${code.toUpperCase()}/`,
      `/template/${code}`,
    ])
      expect(parseInvite(link, origin), link).toEqual({ template: code });
    expect(
      parseInvite(`https://other.example/template/${code}/?x=y`, origin),
    ).toEqual({
      error: "foreign",
      invite: {
        host: "other.example",
        url: `https://other.example/template/${code}`,
      },
    });
    expect(parseInvite("/template/kurz", origin)).toEqual({ error: "invalid" });
  });

  it("refuses a link to another Gelabber server and says where it leads", () => {
    const parsed = parseInvite(`https://other.example/invite/${code}`, origin);
    expect(parsed).toEqual({
      error: "foreign",
      invite: {
        host: "other.example",
        url: `https://other.example/invite/${code}`,
      },
    });
    expect(inviteInputMessage({ error: "foreign", invite: null })).toBe(
      "Dieser Link gehört zu einem anderen Gelabber-Server.",
    );
  });

  it("keeps only scheme, host and code of a link to another server", () => {
    const invite = (input: string) => {
      const parsed = parseInvite(input, origin);
      return "error" in parsed && parsed.error === "foreign"
        ? parsed.invite
        : undefined;
    };
    expect(
      invite(
        `http://gelabber.example@other.example:8080/invite/${code.toUpperCase()}/?next=x#y`,
      ),
    ).toEqual({
      host: "other.example:8080",
      url: `http://other.example:8080/invite/${code}`,
    });
    // A Cyrillic "е": the name that looks alike shows as what it is.
    expect(invite(`https://gelabb\u0435r.example/invite/${code}`)?.host).toBe(
      "xn--gelabbr-dhg.example",
    );
    // Cut at the end, it would pass for this instance.
    const long = `gelabber.example.${"a".repeat(30)}.other.example`;
    expect(invite(`https://${long}/invite/${code}`)).toEqual({
      host: `…${"a".repeat(17)}.other.example`,
      url: `https://${long}/invite/${code}`,
    });
  });

  it.each([
    `other.example/invite/${code}`,
    "https://other.example/invite/kurz",
    `https://other.example/s/${code}`,
    `https://other.example/app/invite/${code}`,
    "https://other.example/",
  ])("does not offer to open %s", (input) => {
    expect(parseInvite(input, origin)).toEqual({
      error: "foreign",
      invite: null,
    });
  });

  it("reports empty and malformed input", () => {
    expect(parseInvite("   ", origin)).toEqual({ error: "empty" });
    expect(parseInvite("hallo welt", origin)).toEqual({ error: "invalid" });
    expect(parseInvite(`https://gelabber.example/s/${code}`, origin)).toEqual({
      error: "invalid",
    });
    // Half an escape, as typed on the way to something else.
    expect(parseInvite("/invite/%", origin)).toEqual({ error: "invalid" });
    // 0, o, 1, l and i never occur in a code.
    expect(parseInvite("k7xm2pqrstu0", origin)).toEqual({ error: "invalid" });
  });
});

describe("invite expiry", () => {
  const now = Date.parse("2026-10-21T12:00:00Z");
  const at = (ms: number) => new Date(now + ms).toISOString();

  it("says when a link runs out, in words", () => {
    expect(inviteExpiry(at(6 * 86_400_000), now)).toBe("läuft in 6 Tagen ab");
    expect(inviteExpiry(at(86_400_000), now)).toBe("läuft morgen ab");
    expect(inviteExpiry(at(3 * 3_600_000), now)).toBe("läuft in 3 Stunden ab");
    expect(inviteExpiry(at(90_000), now)).toBe("läuft in 2 Minuten ab");
    expect(inviteExpiry(at(10_000), now)).toBe("läuft in 1 Minute ab");
  });

  // GEL-817: the day by the calendar, not by 24 hours.
  it("names the day the link ends on", () => {
    const day = (date: number, hour: number) => new Date(2026, 9, date, hour);
    const ends = (from: Date, to: Date) =>
      inviteExpiry(to.toISOString(), from.getTime());
    // Monday 22:00 to Wednesday 08:00, then to Tuesday 23:00.
    expect(ends(day(19, 22), day(21, 8))).toBe("läuft übermorgen ab");
    expect(ends(day(19, 22), day(20, 23))).toBe("läuft morgen ab");
    // Monday 01:00 to Tuesday 14:00.
    expect(ends(day(19, 1), day(20, 14))).toBe("läuft morgen ab");
  });

  it("has nothing to say about links without an end", () => {
    expect(inviteExpiry(null, now)).toBeNull();
    expect(inviteExpiry(at(-1), now)).toBe("abgelaufen");
  });
});

describe("invite input and expiry in English", () => {
  const now = Date.parse("2026-10-21T12:00:00Z");
  const at = (ms: number) => new Date(now + ms).toISOString();
  afterEach(() => setLocale("de", { persist: false }));

  it("says what is wrong and when a link runs out", () => {
    setLocale("en", { persist: false });
    expect(inviteInputMessage({ error: "foreign", invite: null })).toBe(
      "This link belongs to another Gelabber server.",
    );
    expect(inviteExpiry(at(86_400_000), now)).toBe("expires tomorrow");
    expect(inviteExpiry(at(3 * 3_600_000), now)).toBe("expires in 3 hours");
    expect(inviteExpiry(at(-1), now)).toBe("expired");
  });
});
