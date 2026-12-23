import { describe, expect, it } from "vitest";

import {
  CONTENT_MAX,
  DEFAULT_ATTACHMENT_LIMITS as limits,
  decodeText,
  inferContentType,
  isImageType,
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

  it("rejects the size the API would reject", () => {
    expect(
      validateAttachment(
        {
          name: "big.png",
          size: limits.file + 1,
        },
        limits,
      ),
    ).toEqual({ field: "size", code: "too_long" });
    expect(validateAttachment({ name: "ok.png", size: 12 }, limits)).toBeNull();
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

  it("attaches any other type as a plain download (GEL-305)", () => {
    for (const file of [
      { name: "setup.exe", type: "application/x-msdownload" },
      { name: "film.mkv", type: "video/x-matroska" },
      { name: "notiz.xyz", type: "" },
      { name: "Makefile", type: "" },
      { name: "a.constructor", type: "" },
      // Never a picture and never a text preview.
      { name: "page.html", type: "text/html" },
      { name: "page.htm", type: "" },
      { name: "logo.svg", type: "image/svg+xml" },
      { name: "daten.xml", type: "text/xml" },
    ]) {
      expect(inferContentType(file), file.name).toBe(
        "application/octet-stream",
      );
      expect(validateAttachment({ ...file, size: 4 }, limits)).toBeNull();
    }
  });

  it("names HEIC and AVIF photos, also where the browser does not", () => {
    expect(inferContentType({ name: "IMG_1.HEIC", type: "" })).toBe(
      "image/heic",
    );
    expect(inferContentType({ name: "a.heif", type: "image/heif" })).toBe(
      "image/heif",
    );
    for (const type of ["", "image/avif"]) {
      expect(inferContentType({ name: "bild.AVIF", type })).toBe("image/avif");
    }
    // Saved, not shown: the server has no thumbnail of them.
    expect(isImageType("image/avif")).toBe(false);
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
