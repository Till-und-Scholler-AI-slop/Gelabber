import type { CSSProperties } from "react";

import { paletteColor, roleColorVar } from "../servers/roles.ts";
import type { RoleColor } from "../servers/types.ts";
import "./roleDot.css";

/** A role's dot. The owner's is the accent, the base role's muted. A role
 * without a colour has none: an empty place keeps names in a list aligned. */
export function RoleDot({ color }: { color: RoleColor | "owner" | "base" }) {
  const shown =
    color === "owner" || color === "base" ? color : paletteColor(color);
  if (!shown)
    return <span className="role-dot role-dot--none" aria-hidden="true" />;
  const background =
    shown === "owner"
      ? "var(--lr-accent)"
      : shown === "base"
        ? "var(--lr-muted)"
        : roleColorVar(shown);
  return (
    <span
      className="role-dot"
      style={{ background } as CSSProperties}
      aria-hidden="true"
    />
  );
}
