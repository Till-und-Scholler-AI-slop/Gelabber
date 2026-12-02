import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { NotificationOfferView } from "./NotificationOffer.tsx";

const nothing = () => {};

describe("notification offer", () => {
  it("offers to turn notifications on, or to leave it", () => {
    const html = renderToStaticMarkup(
      <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />,
    );
    expect(html).toContain("Verpasse keine Nachricht");
    expect(html).toMatch(
      /<button[^>]*>Benachrichtigungen einschalten<\/button>/,
    );
    expect(html).toMatch(/<button[^>]*>Nicht jetzt<\/button>/);
  });

  it("says so where the browser could not ask", () => {
    const html = renderToStaticMarkup(
      <NotificationOfferView
        show
        failed
        onAccept={nothing}
        onDismiss={nothing}
      />,
    );
    expect(html).toContain(
      '<p role="alert">Die Berechtigung konnte nicht abgefragt werden.',
    );
  });

  it("keeps an empty live region while there is nothing to offer", () => {
    expect(
      renderToStaticMarkup(
        <NotificationOfferView
          show={false}
          onAccept={nothing}
          onDismiss={nothing}
        />,
      ),
    ).toBe('<div role="status" class="gel-offer"></div>');
  });
});
