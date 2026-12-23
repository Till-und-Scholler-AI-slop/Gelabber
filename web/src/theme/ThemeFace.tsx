import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { fadeTheme, type ThemeDefinition } from "./model.ts";
import { themeName } from "./presets.ts";
import { ThemePreview } from "./ThemePreview.tsx";

/** A theme on its card, in the gallery and in a chat: the small picture of
 * the app, name, mode, style and colours. */
export function ThemeFace({ theme }: { theme: ThemeDefinition }) {
  const t = useT(themes);
  const saturation = useInterfacePreferences((s) => s.saturation);
  const { background, surface, text, accent } = fadeTheme(
    theme,
    saturation,
  ).colors;
  return (
    <>
      <ThemePreview theme={theme} small />
      <span className="theme-card-description">
        <strong>{themeName(theme)}</strong>
        <span>
          {t(`mode.${theme.mode}`)} · {t(`style.${theme.style}`)}
        </span>
        <span className="theme-swatches" aria-hidden="true">
          {[background, surface, text, accent].map((color, i) => (
            <i key={i} style={{ background: color }} />
          ))}
        </span>
      </span>
    </>
  );
}
