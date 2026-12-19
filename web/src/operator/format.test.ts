import { afterEach, describe, expect, it } from "vitest";

import { formatFromNow } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  formatBytes as bytesWithNbsp,
  formatCount,
  formatLanguage,
  placePath,
  reportedServerPath,
} from "./format.ts";

// Intl puts a no-break space between number and unit.
const formatBytes = (bytes: number) =>
  bytesWithNbsp(bytes).replace(/\u00a0/g, " ");

afterEach(() => setLocale("de", { persist: false }));

const now = Date.UTC(2026, 10, 10, 12, 0);
const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

describe("operator formats", () => {
  it("writes sizes as the reference does, in German", () => {
    expect(formatBytes(6_800_000_000)).toBe("6,8 GB");
    expect(formatBytes(340_000_000)).toBe("340 MB");
    expect(formatBytes(1_200_000_000)).toBe("1,2 GB");
    expect(formatBytes(80_000_000)).toBe("80 MB");
    expect(formatBytes(999_600_000)).toBe("1 GB");
    expect(formatBytes(512)).toBe("512 Byte");
    expect(formatBytes(0)).toBe("0 Byte");
  });

  it("writes sizes and counts in British English after a switch", () => {
    setLocale("en", { persist: false });
    expect(formatBytes(6_800_000_000)).toBe("6.8 GB");
    expect(formatBytes(340_000_000)).toBe("340 MB");
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(512)).toBe("512 bytes");
    expect(formatCount(12345)).toBe("12,345");
    setLocale("de", { persist: false });
    expect(formatCount(12345)).toBe("12.345");
  });

  it("says when, relative to now, in both languages", () => {
    expect(formatFromNow(now - 20_000, now)).toBe("in dieser Minute");
    expect(formatFromNow(now - 5 * MINUTE, now)).toBe("vor 5 Minuten");
    expect(formatFromNow(now - DAY, now)).toBe("gestern");
    expect(formatFromNow(new Date(now + 3 * DAY).toISOString(), now)).toBe(
      "in 3 Tagen",
    );
    // An invitation made for 7 days, a moment later, still reads 7 days.
    expect(formatFromNow(now + 7 * DAY - 5_000, now)).toBe("in 7 Tagen");
    expect(formatFromNow(now + 30 * DAY - 5_000, now)).toBe("in 30 Tagen");
    expect(formatFromNow(now + 59 * MINUTE + 50_000, now)).toBe("in 1 Stunde");
    setLocale("en", { persist: false });
    expect(formatFromNow(now - 5 * MINUTE, now)).toBe("5 minutes ago");
    expect(formatFromNow(now - 2 * 60 * MINUTE, now)).toBe("2 hours ago");
    expect(formatFromNow(now - 60 * DAY, now)).toBe("2 months ago");
    expect(formatFromNow(now - 400 * DAY, now)).toBe("last year");
  });

  it("names a listing's language in the interface's language", () => {
    expect(formatLanguage("de")).toBe("Deutsch");
    expect(formatLanguage("uk")).toBe("Ukrainisch");
    expect(formatLanguage("zz")).toBe("zz");
    setLocale("en", { persist: false });
    expect(formatLanguage("de")).toBe("German");
  });
});

describe("Server öffnen from a report", () => {
  const server = {
    id: "s1",
    name: "Film & Kino",
    member: false,
    directory: "off" as const,
    blocked: false,
  };

  it("opens the server for a member, listed or not", () => {
    expect(reportedServerPath({ ...server, member: true })).toBe("/s/s1");
    expect(
      reportedServerPath({ ...server, member: true, directory: "listed" }),
    ).toBe("/s/s1");
  });

  it("else finds the listing in the directory by name", () => {
    expect(reportedServerPath({ ...server, directory: "listed" })).toBe(
      "/discover?q=Film%20%26%20Kino",
    );
  });

  it("leads nowhere for a server the directory does not show", () => {
    expect(reportedServerPath(server)).toBeNull();
    expect(reportedServerPath({ ...server, directory: "delisted" })).toBeNull();
    // The directory leaves blocked servers out.
    expect(
      reportedServerPath({ ...server, directory: "listed", blocked: true }),
    ).toBeNull();
  });
});

describe("the place of a feedback entry", () => {
  it("is the channel, or the server alone", () => {
    const server = { id: "s1", name: "Lobby" };
    expect(
      placePath({ server, channel: { id: "c1", name: "allgemein" } }),
    ).toBe("/s/s1/c/c1");
    expect(placePath({ server, channel: null })).toBe("/s/s1");
  });
});
