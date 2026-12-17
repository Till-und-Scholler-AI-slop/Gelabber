// Usernames (GEL-269), mirroring `validate::username` of the API
// (`backend/api/src/auth/validate.rs`): what a typed one becomes, whether it
// is valid, and what to suggest for a display name.

import type { FieldCode } from "../api/client.ts";

export const USERNAME_MIN = 2;
export const USERNAME_MAX = 32;

/** A typed username as it is checked and sent: `" @Lena "` is `lena`. */
export function normaliseUsername(raw: string): string {
  return raw.trim().replace(/^@/, "").toLowerCase();
}

/** Why a username cannot be sent; `null` when it can. */
export function validateUsername(raw: string): FieldCode | null {
  const value = normaliseUsername(raw);
  const count = Array.from(value).length;
  if (count === 0) return "required";
  if (count > USERNAME_MAX) return "too_long";
  if (!/^[a-z0-9_.]+$/.test(value) || value.includes("..")) return "invalid";
  return count < USERNAME_MIN ? "too_short" : null;
}

/** `Lena Müller` is `lena.mueller`; `""` when nothing of `name` is left. */
export function suggestUsername(name: string): string {
  return name
    .normalize("NFKD")
    .toLowerCase()
    .replace(/ß/g, "ss")
    .replace(/([aou])\u0308/g, "$1e")
    .replace(/[\s-]+/g, ".")
    .replace(/[^a-z0-9_.]/g, "")
    .replace(/\.{2,}/g, ".")
    .replace(/^\.|\.$/g, "")
    .slice(0, USERNAME_MAX)
    .replace(/\.$/, "");
}
