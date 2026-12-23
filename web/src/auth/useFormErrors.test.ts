import { describe, expect, it } from "vitest";

import { fieldSummary } from "./useFormErrors.ts";

describe("form errors", () => {
  it("announces several field errors as one summary", () => {
    expect(fieldSummary({})).toBeNull();
    // One error: focus moves to its field, which reads it out.
    expect(fieldSummary({ email: "E-Mail fehlt." })).toBeNull();
    expect(fieldSummary({ name: "Name fehlt.", email: "E-Mail fehlt." })).toBe(
      "Bitte die markierten Felder prüfen.",
    );
  });
});
