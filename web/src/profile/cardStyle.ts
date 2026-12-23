// How a person's card is drawn (GEL-335): the effect behind it, its frame,
// and its colours mixed with their accent colour. The desktop app draws the
// same (desktop/ui/src/screens/settings/card_style.rs).

import { safeColor } from "../auth/rules.ts";
import type { CardFrame, ProfileEffect } from "../auth/types.ts";
import type { NamePaint } from "../people/nameStyle.ts";
import {
  contrast,
  derivedColors,
  isHighContrast,
  mix,
  type Saturation,
  type ThemeDefinition,
} from "../theme/model.ts";

export const PROFILE_EFFECTS: readonly ProfileEffect[] = [
  "shimmer",
  "stars",
  "confetti",
];
export const CARD_FRAMES: readonly CardFrame[] = ["line", "double", "gradient"];

/** An effect this client knows, or `null`: one a newer server knows shows
 * as none. */
export function profileEffect(
  value: string | null | undefined,
): ProfileEffect | null {
  return PROFILE_EFFECTS.find((effect) => effect === value) ?? null;
}

/** As `profileEffect`, for the card's frame. */
export function cardFrame(value: string | null | undefined): CardFrame | null {
  return CARD_FRAMES.find((frame) => frame === value) ?? null;
}

/** Shares of the accent colour, in percent: at most a fifth of the card, and
 * below a twentieth nobody would see it. */
const TINT_MOST = 20;
const TINT_LEAST = 5;
const BORDER_SHARE = 0.4;
const READABLE = 4.5;

/**
 * The card's background and border with `accent` mixed in: as much of it as
 * leaves every text colour on the card, the name's included, at 4.5:1.
 * `null` where the theme's own colours stay: no accent colour, none of it
 * fits, or a high-contrast theme. `theme` is the one drawn at `saturation`.
 */
export function tintedCard(
  theme: ThemeDefinition | null,
  accent: string | null | undefined,
  name: NamePaint,
  saturation: Saturation = "100",
): { background: string; border: string } | null {
  const color = safeColor(accent);
  if (!theme || !color || isHighContrast(theme)) return null;
  const derived = derivedColors(theme, saturation);
  const { panel, text, border } = theme.colors;
  const paints =
    name.kind === "plain"
      ? []
      : name.kind === "own"
        ? [name.color]
        : [name.color, ...(name.color2 ? [name.color2] : [])];
  // As StyledName: a gradient shows only where both its ends read.
  const nameInks = paints.map((paint) => derived.roleNames[paint]);
  const inks = [
    text,
    derived.muted,
    derived.accentText,
    ...(nameInks.every((ink) => ink !== null) ? nameInks : []),
  ];
  for (let share = TINT_MOST; share >= TINT_LEAST; share--) {
    const background = mix(panel, color, share / 100);
    if (inks.every((ink) => contrast(ink, background) >= READABLE))
      return { background, border: mix(border, color, BORDER_SHARE) };
  }
  return null;
}

/**
 * A piece of an effect at rest: its centre, `x` in percent of the card's
 * width and `y` in pixels from its top, its size, when it sets off in
 * milliseconds, and how far it is turned in degrees. They rest on the banner
 * and beside the avatar, where the card has no text.
 */
export type EffectPiece = {
  x: number;
  y: number;
  size: number;
  delay: number;
  turn: number;
};

const piece = (
  x: number,
  y: number,
  size: number,
  delay: number,
  turn = 0,
): EffectPiece => ({ x, y, size, delay, turn });

export const STARS: readonly EffectPiece[] = [
  piece(12, 22, 14, 0),
  piece(30, 50, 10, 300),
  piece(46, 18, 12, 700),
  piece(64, 46, 16, 200),
  piece(80, 20, 10, 900),
  piece(92, 60, 14, 500),
  piece(44, 114, 12, 1100),
  piece(60, 124, 9, 1500),
  piece(77, 112, 15, 1300),
  piece(93, 124, 10, 1700),
];

export const CONFETTI: readonly EffectPiece[] = [
  piece(6, 30, 9, 0, 20),
  piece(15, 44, 9, 350, -35),
  piece(24, 18, 9, 700, 60),
  piece(36, 46, 9, 150, 10),
  piece(44, 74, 9, 500, -50),
  piece(52, 26, 9, 250, 35),
  piece(60, 60, 9, 600, -15),
  piece(70, 20, 9, 50, 70),
  piece(78, 54, 9, 400, 25),
  piece(88, 30, 9, 750, -40),
  piece(95, 72, 9, 200, 15),
  piece(42, 112, 9, 550, -25),
  piece(54, 128, 9, 300, 50),
  piece(66, 110, 9, 650, -60),
  piece(80, 126, 9, 100, 20),
  piece(92, 112, 9, 450, -10),
];
