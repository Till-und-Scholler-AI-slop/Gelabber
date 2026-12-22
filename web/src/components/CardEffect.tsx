import type { CSSProperties } from "react";

import type { ProfileEffect } from "../auth/types.ts";
import { CONFETTI, STARS, type EffectPiece } from "../profile/cardStyle.ts";

const PIECES: Record<ProfileEffect, readonly EffectPiece[]> = {
  shimmer: [],
  stars: STARS,
  confetti: CONFETTI,
};

/**
 * A profile effect behind the card's text (GEL-335): `plays` runs it once,
 * under three seconds, and it rests as a still picture; otherwise only that
 * picture shows. It takes no clicks and says nothing.
 */
export function CardEffect({
  effect,
  plays,
}: {
  effect: ProfileEffect;
  plays: boolean;
}) {
  return (
    <div
      className={`card-effect card-effect--${effect}${plays ? " is-playing" : ""}`}
      aria-hidden="true"
      data-testid="card-effect"
    >
      {PIECES[effect].map(({ x, y, size, delay, turn }) => (
        <i
          key={x}
          style={
            {
              left: `${x}%`,
              top: `${y}px`,
              "--size": `${size}px`,
              "--turn": `${turn}deg`,
              "--delay": `${delay}ms`,
            } as CSSProperties
          }
        />
      ))}
    </div>
  );
}
