import { describe, expect, it } from "vitest";

import { carriesLocalFile } from "./imageDrop.ts";

describe("dropping a picture on the profile", () => {
  it("takes files from the computer", () => {
    expect(carriesLocalFile({ types: ["Files"] })).toBe(true);
  });

  it("leaves an image dragged out of a web page alone", () => {
    // What Chromium and Firefox put on such a drag.
    expect(
      carriesLocalFile({ types: ["text/uri-list", "text/html", "Files"] }),
    ).toBe(false);
  });

  it("leaves text and links alone", () => {
    expect(carriesLocalFile({ types: ["text/plain"] })).toBe(false);
    expect(carriesLocalFile({ types: ["text/uri-list"] })).toBe(false);
    expect(carriesLocalFile(null)).toBe(false);
  });
});
