import { encode } from "uqr";

/** The white margin a scanner needs around the code, in modules. */
const QUIET_ZONE = 4;

/**
 * `text` as a QR code, drawn here: what it holds (the key of an
 * authenticator app) goes to no other service. Always dark on white, as
 * scanners expect, also in a dark theme.
 */
export function QrCode({ text, label }: { text: string; label: string }) {
  const { data, size } = encode(text, { ecc: "M", border: QUIET_ZONE });
  const path = data
    .flatMap((row, y) =>
      row.map((dark, x) => (dark ? `M${x} ${y}h1v1h-1z` : "")),
    )
    .join("");
  return (
    <svg
      role="img"
      aria-label={label}
      viewBox={`0 0 ${size} ${size}`}
      shapeRendering="crispEdges"
      className="qr-code"
    >
      <rect width={size} height={size} fill="#fff" />
      <path d={path} fill="#000" />
    </svg>
  );
}
