import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { Avatar } from "./Avatar.tsx";
import { personTint } from "./initials.ts";

const ADA = "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60";
const BEA = "3796349f-6f8f-4bcf-826f-d2237e2fe9d3";

const tint = (html: string) => html.match(/--avatar-tint:([^;"]+)/)?.[1];

const UPLOADED =
  "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
const LINK = "https://example.org/ada.png";

// The picture itself, still, animated and linked, is in
// Avatar.browser.test.tsx.
describe("avatar tint", () => {
  it("puts initials on one of the tile tints", () => {
    const html = renderToStaticMarkup(
      <Avatar id={ADA} name="Ada" url={null} />,
    );
    expect(html).toMatch(/--avatar-tint:var\(--lr-tile-[1-8]\)/);
    expect(
      renderToStaticMarkup(<Avatar id={ADA} name="Ada" url="" size="lg" />),
    ).toContain(html.match(/--avatar-tint:[^;"]+/)?.[0]);
  });

  it("is picked by the account id, whatever the name", () => {
    const ada = renderToStaticMarkup(<Avatar id={ADA} name="Kim" url={null} />);
    const bea = renderToStaticMarkup(<Avatar id={BEA} name="Kim" url={null} />);
    expect(tint(ada)).toBe("var(--lr-tile-3)");
    expect(tint(bea)).toBe("var(--lr-tile-6)");
    const renamed = renderToStaticMarkup(
      <Avatar id={ADA} name="Ada Lovelace" url={null} />,
    );
    expect(tint(renamed)).toBe(tint(ada));
    expect(renamed).toContain("AL");
  });

  it("is picked by the name where no id is known", () => {
    const html = renderToStaticMarkup(
      <Avatar id={null} name="Ada" url={null} />,
    );
    expect(tint(html)).toBe(personTint("Ada"));
    expect(tint(html)).not.toBe(personTint(ADA));
  });

  it("leaves a picture without a tint", () => {
    for (const url of [UPLOADED, LINK]) {
      const html = renderToStaticMarkup(
        <Avatar id={ADA} name="Ada" url={url} />,
      );
      expect(html).not.toContain("--avatar-tint");
    }
  });
});

describe("decorative avatar", () => {
  it("is hidden from assistive technology next to a written name", () => {
    for (const url of [UPLOADED, LINK]) {
      const html = renderToStaticMarkup(
        <Avatar id={ADA} name="Ada" url={url} decorative />,
      );
      expect(html).toContain('aria-hidden="true"');
      expect(html).not.toContain("Profilbild von Ada");
    }
  });

  it("keeps its name when it stands alone", () => {
    expect(
      renderToStaticMarkup(<Avatar id={ADA} name="Ada" url={UPLOADED} />),
    ).toContain('alt="Profilbild von Ada"');
    const link = renderToStaticMarkup(
      <Avatar id={ADA} name="Ada" url={LINK} />,
    );
    expect(link).toContain('role="img"');
    expect(link).toContain('aria-label="Profilbild von Ada"');
    expect(link).not.toContain("aria-hidden");
  });
});
