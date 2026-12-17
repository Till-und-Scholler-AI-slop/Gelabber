import { describe, expect, it } from "vitest";

import {
  CONTENT_MAX,
  DEFAULT_ATTACHMENT_LIMITS as limits,
  decodeText,
  inferContentType,
  normaliseContent,
  validateAttachment,
  validateAttachmentSet,
  validateContent,
} from "./rules.ts";

describe("message content (mirror of backend/api/src/messages/validate.rs)", () => {
  it("trims and normalises newlines", () => {
    expect(normaliseContent("  hi  ")).toBe("hi");
    expect(normaliseContent("win\r\nline")).toBe("win\nline");
    expect(validateContent("  hallo  ")).toBeNull();
    expect(validateContent("ok\nline\t2")).toBeNull();
  });

  it("rejects empty, too long, and control characters", () => {
    expect(validateContent("   ")).toBe("required");
    expect(validateContent("x".repeat(CONTENT_MAX + 1))).toBe("too_long");
    expect(validateContent("a\u0000b")).toBe("invalid");
  });
});

describe("attachment limits (mirror of backend/api/src/attachments/validate.rs)", () => {
  it("infers type from extension when the browser leaves type empty", () => {
    expect(inferContentType({ name: "cat.PNG", type: "" })).toBe("image/png");
    expect(inferContentType({ name: "a.jpg", type: "image/jpeg" })).toBe(
      "image/jpeg",
    );
  });

  it("rejects type and size the API would reject", () => {
    expect(
      validateAttachment(
        {
          name: "x.exe",
          type: "application/x-msdownload",
          size: 10,
        },
        limits,
      ),
    ).toEqual({ field: "content_type", code: "invalid" });
    expect(
      validateAttachment(
        {
          name: "big.png",
          type: "image/png",
          size: limits.file + 1,
        },
        limits,
      ),
    ).toEqual({ field: "size", code: "too_long" });
    expect(
      validateAttachment(
        { name: "ok.png", type: "image/png", size: 12 },
        limits,
      ),
    ).toBeNull();
  });
});

describe("attachment types and limits (#255)", () => {
  it("declares source files as text and maps browser aliases", () => {
    expect(inferContentType({ name: "main.rs", type: "" })).toBe("text/plain");
    expect(inferContentType({ name: "app.py", type: "text/x-python" })).toBe(
      "text/plain",
    );
    expect(inferContentType({ name: "a.js", type: "text/javascript" })).toBe(
      "text/plain",
    );
    expect(inferContentType({ name: "song.m4a", type: "audio/x-m4a" })).toBe(
      "audio/mp4",
    );
    expect(inferContentType({ name: "clip.mov", type: "" })).toBe(
      "video/quicktime",
    );
    expect(
      inferContentType({ name: "backup.tar.gz", type: "application/x-gzip" }),
    ).toBe("application/gzip");
  });

  it("never accepts HTML or SVG", () => {
    for (const file of [
      { name: "page.html", type: "text/html", size: 4 },
      { name: "logo.svg", type: "image/svg+xml", size: 4 },
      { name: "page.htm", type: "", size: 4 },
    ])
      expect(validateAttachment(file, limits)?.field).toBe("content_type");
  });

  it("limits a message to ten files and 100 MB together", () => {
    const small = { size: 1 };
    expect(validateAttachmentSet(Array(10).fill(small), limits)).toBeNull();
    expect(validateAttachmentSet(Array(11).fill(small), limits)?.code).toBe(
      "too_long",
    );
    expect(
      validateAttachmentSet(Array(5).fill({ size: 21 * 1024 * 1024 }), limits)
        ?.code,
    ).toBe("too_large");
  });

  it("takes the server's limits where it sets larger ones (GEL-614)", () => {
    const mib = 1024 * 1024;
    const larger = { file: 100 * mib, message: 100 * mib };
    const film = { name: "film.mp4", type: "video/mp4", size: 90 * mib };
    expect(validateAttachment(film, limits)?.code).toBe("too_long");
    expect(validateAttachment(film, larger)).toBeNull();
    expect(validateAttachmentSet([film], larger)).toBeNull();
    expect(
      validateAttachment({ ...film, size: 100 * mib + 1 }, larger)?.code,
    ).toBe("too_long");
  });
});

describe("text preview encoding (#255 review)", () => {
  const bytes = (...values: number[]) => new Uint8Array(values);
  it("reads UTF-8, Windows-1252 and UTF-16 with its mark", () => {
    expect(decodeText(new TextEncoder().encode("Größe;Preis"))).toBe(
      "Größe;Preis",
    );
    // Excel CSV on a German system.
    expect(decodeText(bytes(0x47, 0x72, 0xf6, 0xdf, 0x65))).toBe("Größe");
    expect(decodeText(bytes(0xff, 0xfe, 0x61, 0, 0x3b, 0))).toBe("a;");
    expect(decodeText(bytes(0xfe, 0xff, 0, 0x61))).toBe("a");
  });
});
