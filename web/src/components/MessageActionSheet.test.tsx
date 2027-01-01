import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { ImageActions } from "./imageActions.ts";
import { MessageActionItems } from "./MessageActionSheet.tsx";

const noop = () => {};
const labels = (html: string) =>
  [
    ...html.matchAll(
      /role="menuitem"[^>]*>(?:<svg.*?<\/svg>)?<span class="shell-menu-label"[^>]*>([^<]+)</g,
    ),
  ].map((match) => match[1]);

describe("message action sheet", () => {
  it("offers quick reactions, then reply, edit, copy and delete last", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems
        actions={{
          react: noop,
          moreReactions: noop,
          reply: noop,
          edit: noop,
          copy: noop,
          remove: noop,
        }}
        onDone={noop}
      />,
    );
    for (const emoji of ["👍", "❤️", "😂", "😮", "😢", "🎉"])
      expect(html).toContain(`aria-label="Mit ${emoji} reagieren"`);
    expect(html).toContain('aria-label="Andere Reaktion auswählen"');
    expect(labels(html)).toEqual([
      "Antworten",
      "Bearbeiten",
      "Text kopieren",
      "Löschen",
    ]);
    expect(html).toContain('title="Löschen (Umschalt: ohne Nachfrage)"');
  });

  it("puts Nachricht melden after copying, before delete", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems
        actions={{ copy: noop, report: noop, remove: noop }}
        onDone={noop}
      />,
    );
    expect(labels(html)).toEqual([
      "Text kopieren",
      "Nachricht melden",
      "Löschen",
    ]);
    expect(html.indexOf("Nachricht melden")).toBeLessThan(html.indexOf("<hr"));
  });

  it("keeps what is wanted less often behind Mehr, above delete", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems
        actions={{
          copy: noop,
          copyLink: noop,
          markUnread: noop,
          report: noop,
          remove: noop,
        }}
        onDone={noop}
      />,
    );
    expect(labels(html)).toEqual(["Text kopieren", "Mehr", "Löschen"]);
  });

  it("leaves out what the viewer may not do", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems actions={{ copy: noop }} onDone={noop} />,
    );
    expect(labels(html)).toEqual(["Text kopieren"]);
    expect(html).not.toContain("reagieren");
    expect(html).not.toContain("<hr");
  });

  it("offers Reaktionen ansehen where someone reacted (GEL-100)", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems
        actions={{ reply: noop, viewReactions: noop, copy: noop }}
        onDone={noop}
      />,
    );
    expect(labels(html)).toEqual([
      "Antworten",
      "Text kopieren",
      "Reaktionen ansehen",
    ]);
  });

  it("marks a reaction already given as one to take back", () => {
    const html = renderToStaticMarkup(
      <MessageActionItems
        actions={{ react: noop }}
        mine={["👍"]}
        onDone={noop}
      />,
    );
    expect(html).toContain('aria-label="Reaktion 👍 entfernen"');
    expect(html).toContain('aria-label="Mit ❤️ reagieren"');
  });

  const link = "https://a.example/rules";
  const picture: ImageActions = {
    copyLink: async () => ({ text: "", failed: false }),
    save: noop,
    share: async () => "done",
  };
  const sheet = (props: Partial<Parameters<typeof MessageActionItems>[0]>) =>
    renderToStaticMarkup(
      <MessageActionItems
        actions={{ react: noop, reply: noop, copyLink: noop }}
        onDone={noop}
        {...props}
      />,
    );

  it("starts with a held link, above the message's own entries (GEL-343)", () => {
    const html = sheet({ held: true, link });
    expect(labels(html)).toEqual([
      "Link kopieren",
      "Link öffnen",
      "Antworten",
      "Nachrichtenlink kopieren",
    ]);
    expect(html.indexOf(link)).toBeLessThan(html.indexOf("Link kopieren"));
    expect(html.indexOf("Link öffnen")).toBeLessThan(
      html.indexOf("Mit 👍 reagieren"),
    );
  });

  it("puts a held picture's entries before those of the link it stands for", () => {
    const html = sheet({ held: true, link, image: picture });
    expect(html.indexOf("Bild speichern")).toBeLessThan(
      html.indexOf("Teilen …"),
    );
    expect(html.indexOf("Teilen …")).toBeLessThan(html.indexOf(link));
    expect(html.indexOf(link)).toBeLessThan(html.indexOf("Link öffnen"));
  });

  it("keeps a right-clicked picture's entries below the reactions, without sharing", () => {
    const html = sheet({ image: picture });
    expect(labels(html)).toEqual([
      "Link kopieren",
      "Bild speichern",
      "Antworten",
      "Nachrichtenlink kopieren",
    ]);
    expect(html.indexOf("Mit 👍 reagieren")).toBeLessThan(
      html.indexOf("Bild speichern"),
    );
    expect(html).not.toContain("Teilen …");
  });
});
