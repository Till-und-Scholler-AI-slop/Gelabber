import { useState } from "react";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { isColor } from "./model.ts";
import "./themes.css";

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
      </div>
    </label>
  );
}
