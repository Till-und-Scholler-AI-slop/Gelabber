const HIDDEN = "\u2022\u2022\u2022";

/**
 * An address as Sicherheit shows it until "Anzeigen" (GEL-273):
 * `lena@example.test` → `l•••@example.test`. The same rule as the backend
 * and the desktop app: the first character of the local part, three
 * bullets, and the domain from the last `@` on. Without a local part only
 * the bullets.
 */
export function maskEmail(address: string): string {
  const at = address.lastIndexOf("@");
  if (at <= 0) return HIDDEN;
  const first = String.fromCodePoint(address.codePointAt(0)!);
  return `${first}${HIDDEN}${address.slice(at)}`;
}
