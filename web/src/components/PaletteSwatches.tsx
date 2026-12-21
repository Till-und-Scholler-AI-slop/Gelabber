import type { CSSProperties } from "react";

import { paletteColor, roleColorVar } from "../servers/roles.ts";
import type { RoleColor } from "../servers/types.ts";
import "./roleDot.css";

/** A row of palette colours to pick one from, a radio group named by the
 * element `labelledBy`; "none" is the struck-through empty ring. */
export function PaletteSwatches<C extends RoleColor>({
  name,
  labelledBy,
  colors,
  checked,
  label,
  disabled = false,
  onPick,
}: {
  name: string;
  labelledBy: string;
  colors: readonly C[];
  checked: C | null;
  label: (color: C) => string;
  disabled?: boolean;
  onPick: (color: C) => void;
}) {
  return (
    <div
      className="palette-swatches"
      role="radiogroup"
      aria-labelledby={labelledBy}
    >
      {colors.map((color) => {
        const shown = paletteColor(color);
        return (
          <input
            key={color}
            type="radio"
            name={name}
            className={shown ? "role-swatch" : "role-swatch role-swatch--none"}
            style={
              shown
                ? ({ background: roleColorVar(shown) } as CSSProperties)
                : undefined
            }
            aria-label={label(color)}
            title={label(color)}
            checked={checked === color}
            disabled={disabled}
            onChange={() => onPick(color)}
          />
        );
      })}
    </div>
  );
}
