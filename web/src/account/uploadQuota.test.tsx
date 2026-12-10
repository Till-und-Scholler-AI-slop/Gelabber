import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";

import { formatTime } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  formatQuotaBytes,
  quotaLine,
  UploadQuotaRows,
} from "./uploadQuota.tsx";

const MIB = 1024 * 1024;
const GIB = 1024 * MIB;
const resets_at = "2026-12-11T00:00:00Z";

describe("upload quota (GEL-227)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("shows today's uploads against the limit and when it resets", () => {
    setLocale("en", { persist: false });
    expect(quotaLine({ used: 320 * MIB, limit: GIB, resets_at })).toBe(
      `Uploaded today: 320 MB of 1 GB, resets at ${formatTime(resets_at)}`,
    );
    setLocale("de", { persist: false });
    expect(quotaLine({ used: 320 * MIB, limit: GIB, resets_at })).toBe(
      `Heute hochgeladen: 320 MB von 1 GB, wird um ${formatTime(resets_at)} zurückgesetzt`,
    );
  });

  it("says there is no daily limit where the operator turned it off", () => {
    setLocale("en", { persist: false });
    expect(quotaLine({ used: 0, limit: null, resets_at })).toBe(
      "Uploaded today: 0 MB. No daily limit.",
    );
  });

  it("says deleting files does not give the quota back", () => {
    setLocale("en", { persist: false });
    const html = renderToStaticMarkup(
      <UploadQuotaRows quota={{ used: 0, limit: GIB, resets_at }} />,
    );
    expect(html).toContain("Deleting files does not free up the quota.");
  });

  it("rounds sizes to whole units below a gigabyte", () => {
    setLocale("en", { persist: false });
    expect(formatQuotaBytes(0)).toBe("0 MB");
    expect(formatQuotaBytes(100)).toBe("1 KB");
    expect(formatQuotaBytes(12 * 1024)).toBe("12 KB");
    expect(formatQuotaBytes(320.4 * MIB)).toBe("320 MB");
    expect(formatQuotaBytes(GIB)).toBe("1 GB");
    expect(formatQuotaBytes(1.5 * GIB)).toBe("1.5 GB");
    setLocale("de", { persist: false });
    expect(formatQuotaBytes(1.5 * GIB)).toBe("1,5 GB");
  });
});
