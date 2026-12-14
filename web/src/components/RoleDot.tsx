import type { CSSProperties, ReactNode } from "react";

import { roleColorVar } from "../servers/roles.ts";
import type { RoleColor } from "../servers/types.ts";
import "./roleDot.css";

/** A role's dot. The owner's is the accent, the base role's muted. */
export function RoleDot({ color }: { color: RoleColor | "owner" | "base" }) {
  const background =
    color === "owner"
      ? "var(--lr-accent)"
      : color === "base"
        ? "var(--lr-muted)"
        : roleColorVar(color);
  return (
    <span
      className="role-dot"
      style={{ background } as CSSProperties}
      aria-hidden="true"
    />
  );
}

/**
 * A member's name in the colour of their highest role (GEL-321) where the
 * theme reads it at 4.5:1; elsewhere the name keeps its colour and the
 * role's dot follows it (`--lr-role-*-name`, `-dot` in theme/model.ts).
 */
export function RoleName({
  color,
  className,
  children,
}: {
  color: RoleColor | null;
  className?: string;
  children: ReactNode;
}) {
  if (!color) return <span className={className}>{children}</span>;
  const style = {
    "--role-name": `var(--lr-role-${color}-name)`,
    "--role-dot": `var(--lr-role-${color}-dot)`,
    "--role-color": roleColorVar(color),
  } as CSSProperties;
  return (
    <span
      className={className ? `role-name ${className}` : "role-name"}
      style={style}
    >
      {children}
      <span className="role-name__dot" aria-hidden="true" />
    </span>
  );
}
