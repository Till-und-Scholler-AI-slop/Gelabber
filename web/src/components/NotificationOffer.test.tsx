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

  it("promises no browser prompt where the browser allows them already", () => {
    const html = renderToStaticMarkup(
      <NotificationOfferView
        show
        prompts={false}
        onAccept={nothing}
        onDismiss={nothing}
      />,
    );
    expect(html).toContain("im Hintergrund ist?");
    expect(html).not.toContain("Dein Browser fragt");
  });

  it("after the answer says that they are on, or where to allow them", () => {
    const on = renderToStaticMarkup(
      <NotificationOfferView
        show
        phase="on"
        onAccept={nothing}
        onDismiss={nothing}
      />,
    );
    expect(on).toContain(
      "Benachrichtigungen sind an. Ändern kannst du das unter Einstellungen → Benachrichtigungen.",
    );
    expect(on).not.toContain("<button");
    const blocked = renderToStaticMarkup(
      <NotificationOfferView
        show
        phase="blocked"
        onAccept={nothing}
        onDismiss={nothing}
      />,
    );
    expect(blocked).toContain("Dein Browser blockiert Benachrichtigungen.");
    expect(blocked).toMatch(/<button[^>]*>Schließen<\/button>/);
    expect(blocked).not.toContain("Einschalten");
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
    ).toBe('<p role="status" class="gel-offer__announce"></p>');
  });
});
