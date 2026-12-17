import { describe, expect, it } from "vitest";

import {
  REPORT_DETAILS_MAX,
  REPORT_REASONS,
  validateReportDetails,
} from "./rules.ts";

describe("report rules", () => {
  it("checks a report's details like operator's route", () => {
    expect(REPORT_REASONS).toEqual([
      "spam",
      "harassment",
      "sexual",
      "illegal",
      "other",
    ]);
    expect(validateReportDetails("", "spam")).toBeNull();
    expect(validateReportDetails("", "other")).toBe("required");
    expect(validateReportDetails("   ", "other")).toBe("required");
    expect(
      validateReportDetails("Zeile eins\nZeile zwei\t", "other"),
    ).toBeNull();
    expect(validateReportDetails("a\u0000b", "spam")).toBe("invalid");
    expect(
      validateReportDetails("ä".repeat(REPORT_DETAILS_MAX), "spam"),
    ).toBeNull();
    expect(
      validateReportDetails("x".repeat(REPORT_DETAILS_MAX + 1), "other"),
    ).toBe("too_long");
  });
});
