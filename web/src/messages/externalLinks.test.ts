import { describe, expect, it } from "vitest";

import { parseTrustedDomains, trustedDomain } from "./externalLinks.tsx";

describe("trusted domains (GEL-161)", () => {
  it("trusts a host by its lower-cased name without one leading www.", () => {
    expect(trustedDomain("https://www.Example.COM/a?b")).toBe("example.com");
    expect(trustedDomain("http://example.com:8080")).toBe("example.com");
    expect(trustedDomain("https://www.www.example.com")).toBe(
      "www.example.com",
    );
    // The desktop app's key too: `www.` alone stays a name.
    expect(trustedDomain("https://www./")).toBe("www.");
    // A subdomain is a domain of its own.
    expect(trustedDomain("https://docs.example.com")).toBe("docs.example.com");
    // The host the link leads to, not a name before an `@`.
    expect(trustedDomain("https://bank.example@evil.example/")).toBe(
      "evil.example",
    );
    expect(trustedDomain("https://bücher.example")).toBe(
      "xn--bcher-kva.example",
    );
  });

  it("has no domain for other schemes or no address", () => {
    expect(trustedDomain("mailto:a@example.com")).toBeNull();
    expect(trustedDomain("ftp://example.com")).toBeNull();
    expect(trustedDomain("not a link")).toBeNull();
  });

  it("reads the stored list sorted and without duplicates", () => {
    expect(
      parseTrustedDomains(["b.example", "a.example", "b.example"]),
    ).toEqual(["a.example", "b.example"]);
    expect(parseTrustedDomains(["a.example", 3, null])).toEqual(["a.example"]);
    expect(parseTrustedDomains({ 0: "a.example" })).toEqual([]);
    expect(parseTrustedDomains(null)).toEqual([]);
  });
});
