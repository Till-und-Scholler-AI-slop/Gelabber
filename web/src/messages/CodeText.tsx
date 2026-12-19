import type { Token } from "./codeTokens.ts";

/** Coloured code: a span per colour, plain text as it is. */
export function CodeText({ tokens }: { tokens: readonly Token[] }) {
  return tokens.map(({ kind, text }, n) =>
    kind ? (
      <span key={n} className={`lr-code-${kind}`}>
        {text}
      </span>
    ) : (
      text
    ),
  );
}
