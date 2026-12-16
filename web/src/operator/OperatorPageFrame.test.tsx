import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { StartupWarning } from "./types.ts";

const fixture = vi.hoisted(() => ({
  warnings: undefined as StartupWarning[] | undefined,
}));
vi.mock("./queries.ts", () => ({
  useOperatorOverview: () => ({
    data: fixture.warnings ? { warnings: fixture.warnings } : undefined,
  }),
}));

import { OperatorPageFrame } from "./OperatorPageFrame.tsx";

afterEach(() => {
  fixture.warnings = undefined;
  setLocale("de", { persist: false });
});

const render = () =>
  renderToStaticMarkup(
    <OperatorPageFrame page="servers">
      <p>Inhalt</p>
    </OperatorPageFrame>,
  );

describe("the operator page frame", () => {
  it("shows the API's warnings verbatim above the page, each with its docs", () => {
    fixture.warnings = [
      {
        text: "signed in to MinIO as root (MINIO_ROOT_USER): set MINIO_USER",
        docs: "deploy/README.md#minio-user",
      },
      {
        text: "S3_PUBLIC_ENDPOINT https://files.example.test:9000 is not on 443",
        docs: "deploy/README.md#minio-on-443",
      },
    ];
    const html = render();
    expect(html).toContain(
      '<section class="operator-warnings" aria-labelledby="operator-warnings-title"><h2 id="operator-warnings-title">',
    );
    expect(html).toContain("Warnungen</h2>");
    expect(html).toContain(
      '<li><p>signed in to MinIO as root (MINIO_ROOT_USER): set MINIO_USER</p><a href="https://github.com/Till-und-Scholler-AI-slop/Gelabber/blob/main/deploy/README.md#minio-user" target="_blank" rel="noopener noreferrer">Was zu tun ist</a></li>',
    );
    expect(html).toContain("https://files.example.test:9000 is not on 443");
    expect(html).toContain("blob/main/deploy/README.md#minio-on-443");
    // Under the title, above the page's own content.
    expect(html.indexOf("operator-warnings")).toBeGreaterThan(
      html.indexOf("</header>"),
    );
    expect(html.indexOf("operator-warnings")).toBeLessThan(
      html.indexOf("<p>Inhalt</p>"),
    );
    setLocale("en", { persist: false });
    expect(render()).toContain("Warnings</h2>");
    expect(render()).toContain(">What to do</a>");
  });

  it("has no box without warnings, or before the overview is in", () => {
    for (const warnings of [[], undefined]) {
      fixture.warnings = warnings;
      expect(render()).not.toContain("operator-warnings");
    }
  });
});
