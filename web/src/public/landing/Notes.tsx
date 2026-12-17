// The notes at the landing page's end: where a number or a claim about
// Discord comes from. NOTES gives each its number, in the page's order.

import { richPieces } from "../../i18n/catalog.ts";
import type { LandingTexts } from "../text.ts";
import { SOURCES } from "./facts.ts";

const NOTES = [
  { id: "streaming", href: SOURCES.streaming },
  { id: "server" },
  { id: "app" },
  { id: "files", href: SOURCES.files },
  { id: "themes", href: SOURCES.themes },
  { id: "installer" },
] as const;

type NoteId = (typeof NOTES)[number]["id"];

/** The small number behind a claim, linking to its note. */
export function NoteMark({ id }: { id: NoteId }) {
  const number = NOTES.findIndex((note) => note.id === id) + 1;
  return (
    <sup className="lp-mark">
      <a href={`#note-${id}`}>{number}</a>
    </sup>
  );
}

/** A text with one `<link>` in it, as a link to `href`. */
export function Linked({ text, href }: { text: string; href?: string }) {
  return richPieces(text).map((piece) =>
    typeof piece === "string" ? (
      piece
    ) : (
      <a key={piece.text} href={href}>
        {piece.text}
      </a>
    ),
  );
}

export function Notes({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-notes" aria-label={text("note.label")}>
      <ol>
        {NOTES.map((note) => (
          <li key={note.id} id={`note-${note.id}`}>
            <Linked
              text={text(`note.${note.id}`)}
              href={"href" in note ? note.href : undefined}
            />
          </li>
        ))}
      </ol>
      <p>{text("note.marks")}</p>
    </section>
  );
}
