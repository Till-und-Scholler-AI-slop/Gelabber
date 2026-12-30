import { afterEach, describe, expect, it } from "vitest";

import { formatTime, formatWholeBytes } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import { quotaLine } from "./uploadQuota.tsx";

const MIB = 1024 * 1024;
const GIB = 1024 * MIB;
const base = {
  resets_at: "2026-12-11T00:00:00Z",
  file_max: 25 * MIB,
  message_max: 100 * MIB,
};

describe("upload quota (GEL-227)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("shows today's uploads against the limit and when it resets", () => {
    setLocale("en", { persist: false });
    expect(quotaLine({ used: 320 * MIB, limit: GIB, ...base })).toBe(
      `Today 320 MB of 1 GB, resets at ${formatTime(base.resets_at)}`,
    );
    setLocale("de", { persist: false });
    expect(quotaLine({ used: 320 * MIB, limit: GIB, ...base })).toBe(
      `Heute 320 MB von 1 GB, neu ab ${formatTime(base.resets_at)}`,
    );
  });

  it("says there is no daily limit where the operator turned it off", () => {
    setLocale("en", { persist: false });
    expect(quotaLine({ used: 0, limit: null, ...base })).toBe(
      "Today 0 MB, no daily limit",
    );
  });

  it("rounds sizes to whole units below a gigabyte", () => {
    setLocale("en", { persist: false });
    expect(formatWholeBytes(0)).toBe("0 MB");
    expect(formatWholeBytes(100)).toBe("1 KB");
    expect(formatWholeBytes(12 * 1024)).toBe("12 KB");
    expect(formatWholeBytes(320.4 * MIB)).toBe("320 MB");
    expect(formatWholeBytes(GIB)).toBe("1 GB");
    expect(formatWholeBytes(1.5 * GIB)).toBe("1.5 GB");
    setLocale("de", { persist: false });
    expect(formatWholeBytes(1.5 * GIB)).toBe("1,5 GB");
  });
});
