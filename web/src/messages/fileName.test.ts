import { describe, expect, it } from "vitest";

import { fileNameOf, setFileName, typedName } from "./fileName.ts";

describe("names of files not sent yet (GEL-307)", () => {
  it("belong to the very file", () => {
    const a = new File(["a"], "a.png", { type: "image/png" });
    const b = new File(["a"], "a.png", { type: "image/png" });
    setFileName(a, "katze.png");
    expect(fileNameOf(a)).toBe("katze.png");
    expect(fileNameOf(b)).toBe("a.png");
  });

  it.each([
    // Without an extension it keeps the current one.
    ["IMG_1.jpg", "Katze", "Katze.jpg"],
    ["IMG_1.jpg", "Katze.", "Katze.jpg"],
    ["IMG_1.jpg", "Katze ...", "Katze.jpg"],
    ["bericht.pdf", "Bericht v1.2", "Bericht v1.2.pdf"],
    ["bericht.pdf", "2026.12.19", "2026.12.19.pdf"],
    ["bericht.pdf", "Ende. Danke", "Ende. Danke.pdf"],
    ["a.tar.gz", "sicherung", "sicherung.tar.gz"],
    ["film.mp4", ".gitignore", ".gitignore.mp4"],
    // Another extension is the person's change.
    ["notiz.txt", "notiz.md", "notiz.md"],
    ["a.tar.gz", "a.zip", "a.zip"],
    ["a.7z", "b.7Z", "b.7Z"],
    // Nothing to keep.
    ["Makefile", "Regeln", "Regeln"],
    [".gitignore", ".npmignore", ".npmignore"],
    // As the server reads a name (validate.rs `filename`).
    ["a.png", "  fotos/katze.png  ", "katze.png"],
    ["a.png", "C:\\Bilder\\katze.png", "katze.png"],
    ["a.exe", "Rechnung\u202efdp.exe", "Rechnungfdp.exe"],
    ["a.png", "ka\u0000t\nze\u2067.png", "katze.png"],
    ["a.png", `${"😀".repeat(251)}.png`, `${"😀".repeat(251)}.png`],
  ])("%j typed over as %j becomes %j", (current, typed, name) => {
    expect(typedName(current, typed)).toEqual({ name });
  });

  it.each([
    ["a.png", "", "required"],
    ["a.png", "   ", "required"],
    ["a.png", ".", "required"],
    ["a.png", "..", "required"],
    ["a.png", "...", "required"],
    ["Makefile", "..", "required"],
    ["a.png", "fotos/", "required"],
    ["a.png", "\u2067\u2069", "required"],
    // Only the part before the extension was deleted.
    ["a.png", ".png", "required"],
    ["a.tar.gz", ".tar.gz", "required"],
    ["a.png", `${"x".repeat(252)}.png`, "too_long"],
    // The kept extension counts too.
    ["a.png", "x".repeat(252), "too_long"],
  ])("%j refuses %j: %s", (current, typed, error) => {
    expect(typedName(current, typed)).toEqual({ error });
  });
});
