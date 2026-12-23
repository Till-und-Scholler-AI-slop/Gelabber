// "„Nord“ wird angezeigt · Behalten · Zurück" (GEL-224): in the notices under
// the top bar (topNotices.css) on every page while a theme is tried on.

import { useEffect, useEffectEvent } from "react";

import { Button } from "../components/ui/Button.tsx";
import { T, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { themesBusy, useAccountThemes } from "./account.ts";
import { ownThemeId, useDeviceTheme } from "./device.ts";
import { keepPreview } from "./keep.ts";
import { themeTitle } from "./presets.ts";
import {
  endThemePreview,
  escapeEndsPreview,
  previewDefinition,
  previewOver,
  useThemePreview,
} from "./preview.ts";
import "./previewBar.css";

export function ThemePreviewBar() {
  const t = useT(themes);
  const tc = useT(common);
  const { preview: tried, draft } = useThemePreview();
  const account = useAccountThemes();
  const device = useDeviceTheme((s) => s.id);
  const preview = previewOver(
    tried,
    ownThemeId(account.doc, device) ?? account.doc.active,
  );
  const shown = preview !== null;
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    const open = document.querySelector("dialog:modal, details[open]") !== null;
    if (!escapeEndsPreview(event, open)) return;
    event.preventDefault();
    endThemePreview();
  });
  // On the document: after the element that has the focus, and before the
  // window's listeners, which mark the channel as read or close the settings.
  useEffect(() => {
    if (!shown) return;
    const listener = (event: KeyboardEvent) => onKey(event);
    document.addEventListener("keydown", listener);
    return () => document.removeEventListener("keydown", listener);
  }, [shown]);
  if (!preview) return null;
  const name =
    preview.kind === "listed"
      ? themeTitle(preview.id, account.doc)
      : (previewDefinition(preview, draft)?.name.trim() ?? "");
  return (
    <section className="gel-theme-bar" aria-label={t("previewBar.label")}>
      <p role="status">
        <T
          catalog={themes}
          k="previewBar.showing"
          params={{ name: name || t("workbench.newTheme") }}
          tags={{ b: (text) => <strong>{text}</strong> }}
        />
      </p>
      <div>
        <Button
          size="sm"
          variant="primary"
          disabled={themesBusy(account) || !name}
          onClick={() => void keepPreview()}
        >
          {t("action.keep")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          aria-keyshortcuts="Escape"
          onClick={endThemePreview}
        >
          {tc("back")}
        </Button>
      </div>
    </section>
  );
}
