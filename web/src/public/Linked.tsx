import { richPieces } from "../i18n/catalog.ts";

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
