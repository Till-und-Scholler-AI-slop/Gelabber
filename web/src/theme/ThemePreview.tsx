import type { CSSProperties } from "react";

import { HashIcon, SendIcon, SpeakerIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { formatTime } from "../i18n/format.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import {
  fadeTheme,
  sidebarPalette,
  themeVariables,
  type ThemeDefinition,
} from "./model.ts";
import "./themes.css";

// A name in the sample, the same in every language.
const PERSON = "Mara";
const ASKED = new Date(2026, 0, 1, 18, 42);
const ANSWERED = new Date(2026, 0, 1, 18, 43);

/** An excerpt of the app in a theme: channels, two messages and the
 * composer. */
export function ThemePreview({ theme }: { theme: ThemeDefinition }) {
  const t = useT(themes);
  const saturation = useInterfacePreferences((s) => s.saturation);
  const shown = fadeTheme(theme, saturation);
  const sidebars = sidebarPalette(shown);
  const message = (name: string, at: Date, text: string) => (
    <div className="theme-preview-message">
      <i>{name.charAt(0)}</i>
      <div>
        <strong>
          {name} <small>{formatTime(at)}</small>
        </strong>
        <p>{text}</p>
      </div>
    </div>
  );
  return (
    <div
      className="theme-preview"
      style={themeVariables(shown, saturation) as CSSProperties}
      aria-hidden="true"
    >
      <aside
        className="theme-preview-sidebar"
        style={
          sidebars
            ? (themeVariables(sidebars, saturation) as CSSProperties)
            : undefined
        }
      >
        <b>
          <HashIcon size={14} /> {t("preview.general")}
        </b>
        <span>
          <HashIcon size={14} /> {t("preview.games")}
        </span>
        <span>
          <SpeakerIcon size={14} /> {t("preview.livingRoom")}
        </span>
      </aside>
      <div className="theme-preview-chat">
        {message(PERSON, ASKED, t("preview.question"))}
        {message(t("preview.you"), ANSWERED, t("preview.answer"))}
        <div className="theme-preview-composer">
          {t("preview.composer")}
          <b>
            <SendIcon size={13} />
          </b>
        </div>
      </div>
    </div>
  );
}

/** The four colours that tell a theme from the others, as the app has them:
 * the sidebar, the page, a field and the main button. */
export function ThemeSwatch({ theme }: { theme: ThemeDefinition }) {
  const saturation = useInterfacePreferences((s) => s.saturation);
  const { panel, background, surface, accent, border } = fadeTheme(
    theme,
    saturation,
  ).colors;
  return (
    <span
      className="theme-swatch"
      style={{ background, borderColor: border }}
      aria-hidden="true"
    >
      <i style={{ background: panel, borderColor: border }} />
      <b style={{ background: surface }} />
      <em style={{ background: accent }} />
    </span>
  );
}
