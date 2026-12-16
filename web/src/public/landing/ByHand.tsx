/** One sentence in two wordings: for a mouse and keys, and for a finger. */
export function ByHand({ mouse, touch }: { mouse: string; touch: string }) {
  return (
    <>
      <span className="lp-by-mouse">{mouse}</span>
      <span className="lp-by-touch">{touch}</span>
    </>
  );
}
