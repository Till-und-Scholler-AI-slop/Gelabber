import { useRef, useState } from "react";

import { MoreIcon } from "../components/Icons.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { nextChipIndex } from "../components/ui/chipKeys.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { themes as texts } from "../i18n/catalogs/themes.ts";
import type { ThemeDefinition } from "./model.ts";
import { themeName } from "./presets.ts";
import { ThemeSwatch } from "./ThemePreview.tsx";

/** Themes to choose from, each its colours and its name. */
export function ThemeTiles({
  label,
  themes,
  chosen,
  disabled,
  onTake,
  onPoint,
  menu,
}: {
  label: string;
  themes: readonly ThemeDefinition[];
  chosen: (id: string) => boolean;
  disabled?: boolean;
  onTake: (theme: ThemeDefinition) => void;
  /** The tile under the pointer or with the keyboard's focus. */
  onPoint?: (theme: ThemeDefinition | null) => void;
  /** What else a theme's "…" offers. */
  menu?: (theme: ThemeDefinition) => MenuEntry[];
}) {
  const tiles = useRef<(HTMLButtonElement | null)[]>([]);
  const checked = themes.findIndex((theme) => chosen(theme.id));
  return (
    <div
      className={menu ? "theme-tiles theme-tiles--all" : "theme-tiles"}
      role="radiogroup"
      aria-label={label}
    >
      {themes.map((theme, index) => (
        <div key={theme.id} className="theme-tile">
          <button
            ref={(element) => {
              tiles.current[index] = element;
            }}
            type="button"
            role="radio"
            aria-checked={index === checked}
            aria-disabled={disabled || undefined}
            tabIndex={index === Math.max(0, checked) ? 0 : -1}
            onClick={() => {
              if (!disabled) onTake(theme);
            }}
            onPointerEnter={(event) => {
              if (event.pointerType === "mouse") onPoint?.(theme);
            }}
            onPointerLeave={() => onPoint?.(null)}
            onFocus={(event) => {
              if (event.currentTarget.matches(":focus-visible"))
                onPoint?.(theme);
            }}
            onBlur={() => onPoint?.(null)}
            onKeyDown={(event) => {
              // The arrows only look: Enter or Space takes the theme.
              const next = nextChipIndex(
                event.key,
                index,
                themes.map(() => false),
              );
              if (next === null) return;
              event.preventDefault();
              tiles.current[next]?.focus();
            }}
          >
            <ThemeSwatch theme={theme} />
            <span className="theme-tile-name">{themeName(theme)}</span>
          </button>
          {menu ? <TileMenu theme={theme} entries={menu(theme)} /> : null}
        </div>
      ))}
    </div>
  );
}

function TileMenu({
  theme,
  entries,
}: {
  theme: ThemeDefinition;
  entries: MenuEntry[];
}) {
  const t = useT(texts);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const label = t("card.menu", { name: themeName(theme) });
  return (
    <>
      <IconButton
        ref={button}
        size="xs"
        className="theme-tile-more"
        label={label}
        icon={<MoreIcon size={16} />}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((now) => !now)}
      />
      <RowMenu
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        entries={entries}
        placement="bottom-end"
      />
    </>
  );
}
