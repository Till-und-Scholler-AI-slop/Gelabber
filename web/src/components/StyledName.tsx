import type { CSSProperties, ReactNode } from "react";

import type { NamePaint, NameStyle } from "../people/nameStyle.ts";
import "./styledName.css";

/** The custom properties a paint draws with (styledName.css); the theme
 * sets `--lr-role-*-name` only for a colour that reads (theme/model.ts). */
function paintVars(paint: NamePaint): CSSProperties | undefined {
  switch (paint.kind) {
    case "plain":
      return undefined;
    case "own":
      return {
        "--name-from": `var(--lr-role-${paint.color}-name)`,
      } as CSSProperties;
    case "role": {
      const { color, color2 } = paint;
      return {
        "--name-from": `var(--lr-role-${color}-name)`,
        ...(color2 ? { "--name-to": `var(--lr-role-${color2}-name)` } : {}),
        "--name-dot": color2
          ? `var(--lr-role-${color}-dot, var(--lr-role-${color2}-dot))`
          : `var(--lr-role-${color}-dot)`,
        "--name-dot-color": `var(--lr-role-${color})`,
      } as CSSProperties;
    }
  }
}

/**
 * A name as `style` draws it (GEL-321, GEL-82): in its font, in its colour
 * or gradient where the theme reads every colour of it at 4.5:1, after it
 * the dot of a role colour that does not read, then the role's icon, read
 * out as the role's name. High contrast and forced colours draw it plain.
 */
export function StyledName({
  style,
  className,
  children,
}: {
  style: NameStyle;
  className?: string;
  children: ReactNode;
}) {
  const { font, paint, icon } = style;
  const text = [
    "styled-name__text",
    font ? `styled-name__text--${font}` : "",
    paint.kind === "role" && paint.color2
      ? "styled-name__text--gradient"
      : paint.kind === "plain"
        ? ""
        : "styled-name__text--color",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <span
      className={className ? `styled-name ${className}` : "styled-name"}
      style={paintVars(paint)}
    >
      <span className={text}>{children}</span>
      {paint.kind === "role" ? (
        <span className="styled-name__dot" aria-hidden="true" />
      ) : null}
      {icon ? (
        <span className="styled-name__icon" role="img" aria-label={icon.role}>
          {icon.emoji}
        </span>
      ) : null}
    </span>
  );
}
