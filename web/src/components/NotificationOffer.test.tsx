import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { NotificationOfferView } from "./NotificationOffer.tsx";

const nothing = () => {};

describe("notification offer", () => {
  it("offers to turn notifications on, or to leave it", () => {
    const html = renderToStaticMarkup(
      <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />,
    );
    expect(html).toContain(
      "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist? Dein Browser fragt gleich um Erlaubnis.",
    );
    expect(html).toMatch(/<button[^>]*>Einschalten<\/button>/);
    expect(html).toMatch(/<button[^>]*>Nicht jetzt<\/button>/);
    // A named region, not a live region around the buttons.
    expect(html).toContain(
      '<section tabindex="-1" class="gel-offer" data-state="open" aria-label="Benachrichtigungen">',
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
    ).toBe('<p role="status" class="gel-offer__announce"></p>');
  });
});
