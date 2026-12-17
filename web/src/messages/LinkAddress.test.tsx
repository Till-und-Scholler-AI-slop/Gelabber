import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { LinkAddress } from "./LinkAddress.tsx";

/** The address as shown, the stressed host in brackets. */
function shown(href: string) {
  return renderToStaticMarkup(<LinkAddress href={href} />)
    .replace(/<strong[^>]*>(.*?)<\/strong>/, "[$1]")
    .replace(/<[^>]+>/g, "");
}

describe("the address before a link to another site (GEL-161)", () => {
  it("shows the whole address and stresses only the host", () => {
    for (const [href, text] of [
      ["https://www.example.com/a?b", "https://[www.example.com]/a?b"],
      [
        "https://bank.example@evil.example/login",
        "https://bank.example@[evil.example]/login",
      ],
      ["https://user:pass@evil.example/", "https://user:pass@[evil.example]/"],
      // A password without a name is not the host either.
      [
        "https://:gelabber.de@evil.example/login",
        "https://:gelabber.de@[evil.example]/login",
      ],
      ["http://example.com:8080/x", "http://[example.com]:8080/x"],
    ]) {
      expect(shown(href!)).toBe(text);
    }
  });
});
