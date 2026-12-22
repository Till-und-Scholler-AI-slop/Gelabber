import type { ReactNode } from "react";

import type { AvatarDecoration } from "../auth/types.ts";
import { accentStyle, isDecoration } from "./profileStyle.ts";

/**
 * Draws the chosen avatar decoration around `children` (an `Avatar`) in the
 * person's accent color. Pure CSS, so nothing is fetched for it; without a
 * decoration the avatar renders untouched.
 */
export function AvatarFrame({
  decoration,
  accent,
  small = false,
  speaking = false,
  children,
}: {
  decoration: AvatarDecoration | null | undefined;
  accent?: string | null | undefined;
  /** An avatar under 32 px: every decoration is a plain ring (GEL-335). */
  small?: boolean;
  /** The speaking ring takes the frame's place. The wrapper stays, so the
   * picture inside does not load again. */
  speaking?: boolean;
  children: ReactNode;
}) {
  if (!isDecoration(decoration)) return <>{children}</>;
  const frame = speaking ? "" : ` gel-deco-${small ? "plain" : decoration}`;
  return (
    <span className={`gel-deco${frame}`} style={accentStyle(accent)}>
      {children}
    </span>
  );
}
