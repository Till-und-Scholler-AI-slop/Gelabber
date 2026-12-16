import { describe, expect, it } from "vitest";

import { DEFAULT_ATTACHMENT_LIMITS, validateAttachment } from "./rules.ts";
import { pasteTooLong, textFile } from "./textFile.ts";

describe("a text as a file", () => {
  it("makes message.txt from the text, in UTF-8 with plain line breaks", async () => {
    const file = textFile("Zeile 1\r\nZeile 2\rä");
    expect(file.name).toBe("message.txt");
    expect(file.type).toBe("text/plain");
    expect(await file.text()).toBe("Zeile 1\nZeile 2\nä");
    expect(file.size).toBe(18);
    expect(validateAttachment(file, DEFAULT_ATTACHMENT_LIMITS)).toBeNull();
  });

  it("counts a paste as the message would be counted", () => {
    expect(pasteTooLong("Hallo ", 6, 6, "a".repeat(1994))).toBe(false);
    expect(pasteTooLong("Hallo ", 6, 6, "a".repeat(1995))).toBe(true);
    // The selection goes away.
    const full = "a".repeat(2000);
    expect(pasteTooLong(full, 0, 2000, "b".repeat(2000))).toBe(false);
    // Trimmed like the server does.
    expect(pasteTooLong("", 0, 0, `${full}   \n`)).toBe(false);
    // "\r\n" is one character.
    expect(pasteTooLong("", 0, 0, "a\r\n".repeat(1000))).toBe(false);
    expect(pasteTooLong("", 0, 0, "ab\r\n".repeat(1000))).toBe(true);
  });
});
