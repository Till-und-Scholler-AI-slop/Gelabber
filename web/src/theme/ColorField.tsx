import { useState } from "react";
import { PipetteIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { isColor } from "./model.ts";
import "./themes.css";

/** Picks a colour from anywhere on the screen, where the browser can. */
type EyeDropper = { open: () => Promise<{ sRGBHex: string }> };
async function pickFromScreen(): Promise<string | null> {
  const { EyeDropper } = window as unknown as {
    EyeDropper: new () => EyeDropper;
  };
  try {
    const { sRGBHex } = await new EyeDropper().open();
    return isColor(sRGBHex) ? sRGBHex.toLowerCase() : null;
  } catch {
    // Called off with Esc.
    return null;
  }
}

/** A colour, picked or typed as `#rrggbb`. What is typed counts once it is
 * one. */
export function ColorField({
  name,
  value,
  onChange,
}: {
  name: string;
  value: string;
  onChange: (color: string) => void;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const t = useT(themes);
  return (
    <label className="theme-color-field">
      <span>{name}</span>
      <div>
        <input
          type="color"
          className="ui-color"
          aria-label={t("color.pickLabel", { name })}
          value={value}
          onChange={(e) => {
            setEditing(null);
            onChange(e.target.value);
          }}
        />
        <Input
          aria-label={t("color.hexLabel", { name })}
          value={editing ?? value}
          pattern="#[0-9a-fA-F]{6}"
          required
          maxLength={7}
          onChange={(e) => {
            setEditing(e.target.value);
            if (isColor(e.target.value)) onChange(e.target.value);
          }}
          onFocus={(e) => e.target.select()}
          onBlur={() => setEditing(null)}
        />
        {"EyeDropper" in window ? (
          <IconButton
            size="sm"
            label={t("color.dropperLabel", { name })}
            icon={<PipetteIcon size={16} />}
            onClick={async () => {
              const color = await pickFromScreen();
              if (color === null) return;
              setEditing(null);
              onChange(color);
            }}
          />
        ) : null}
      </div>
    </label>
  );
}
