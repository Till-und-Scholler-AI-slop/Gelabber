import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));

import { VersionGateView, VersionNoticeView } from "./VersionNotice.tsx";

function render(node: ReactNode): string {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

describe("version notice", () => {
  it("offers a reload outside a call", () => {
    const html = render(<VersionNoticeView show inCall={false} />);
    expect(html).toContain("Neue Version verfügbar.");
    expect(html).toContain(">Neu laden</button>");
    // GEL-514: the live region says the sentence and holds no button.
    expect(html).toContain(
      '<p role="status" class="gel-version__announce">Neue Version verfügbar.</p>',
    );
  });

  // A reload would end the call: it only says what to do afterwards.
  it("waits for the end of a call", () => {
    const html = render(<VersionNoticeView show inCall />);
    expect(html).toContain("Lade die Seite nach dem Anruf neu.");
    expect(html).not.toContain("<button");
  });

  it("keeps an empty live region while there is nothing to say", () => {
    expect(render(<VersionNoticeView show={false} inCall={false} />)).toBe(
      '<div class="gel-version"><p role="status" class="gel-version__announce"></p></div>',
    );
  });

  it("puts a card in place of the page of an unsupported tab", () => {
    const page = <p>Die Seite</p>;
    for (const notice of [null, "reload"] as const)
      expect(
        render(<VersionGateView notice={notice}>{page}</VersionGateView>),
      ).toBe("<p>Die Seite</p>");
    const html = render(
      <VersionGateView notice="unsupported">{page}</VersionGateView>,
    );
    expect(html).not.toContain("Die Seite");
    expect(html).toContain("Diese Seite ist veraltet");
    expect(html).toContain(">Neu laden</button>");
  });
});
