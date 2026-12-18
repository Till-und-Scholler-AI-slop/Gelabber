import { describe, expect, it } from "vitest";

import { maskEmail } from "./maskEmail.ts";

describe("maskEmail", () => {
  it("keeps the first character and the domain", () => {
    expect(maskEmail("lena@example.test")).toBe("l•••@example.test");
  });

  it("splits at the last @", () => {
    expect(maskEmail('"a@b"@example.test')).toBe('"•••@example.test');
  });

  it("keeps a character outside the BMP whole", () => {
    expect(maskEmail("😀lena@example.test")).toBe("😀•••@example.test");
  });

  it("hides everything without an @ or a local part", () => {
    expect(maskEmail("lena")).toBe("•••");
    expect(maskEmail("@example.test")).toBe("•••");
    expect(maskEmail("")).toBe("•••");
  });
});
