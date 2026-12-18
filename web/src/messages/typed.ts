// What is being typed at the caret that opens the suggestion list
// (components/useSuggestions.tsx): `@…` for a mention, `:…` for an emoji.

/** Where it starts (its `@` or `:`) and what follows that so far. */
export type Typed = { start: number; query: string };

/** The draft with `inserted` and a space in place of what was typed, and
 * the caret behind them. */
export function replaceTyped(
  text: string,
  typed: Typed,
  inserted: string,
): { text: string; caret: number } {
  const end = typed.start + 1 + typed.query.length;
  const rest = text.slice(end).replace(/^ /, "");
  return {
    text: `${text.slice(0, typed.start)}${inserted} ${rest}`,
    caret: typed.start + inserted.length + 1,
  };
}
