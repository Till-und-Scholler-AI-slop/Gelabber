/** Bars drawn, whatever the number of samples. */
const BARS = 50;
const HEIGHT = 24;
/** A silent part is still a mark. */
const LOWEST = 2;

function barsPath(levels: readonly number[]): string {
  return Array.from({ length: BARS }, (_, bar) => {
    const from = Math.floor((bar * levels.length) / BARS);
    const to = Math.ceil(((bar + 1) * levels.length) / BARS);
    const level = Math.max(0, ...levels.slice(from, to));
    const height = LOWEST + level * (HEIGHT - LOWEST);
    return `M${bar * 2} ${(HEIGHT - height) / 2}h1v${height}h-1z`;
  }).join("");
}

/** The loudness of a recording as bars, each level 0 to 1; the first
 *  `played` share of them in the accent colour. */
export function Waveform({
  levels,
  played = 0,
}: {
  levels: readonly number[];
  played?: number;
}) {
  const bars = (
    <svg
      viewBox={`0 0 ${BARS * 2 - 1} ${HEIGHT}`}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <path d={barsPath(levels)} />
    </svg>
  );
  return (
    <span className="lr-waveform">
      {bars}
      {played > 0 ? (
        <span
          className="lr-waveform-played"
          style={{ clipPath: `inset(0 ${(1 - played) * 100}% 0 0)` }}
        >
          {bars}
        </span>
      ) : null}
    </span>
  );
}
