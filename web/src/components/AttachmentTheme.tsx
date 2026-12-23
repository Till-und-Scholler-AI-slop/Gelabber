import { useMemo, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { useAttachmentText } from "../messages/queries.ts";
import { themesBusy, useAccountThemes } from "../theme/account.ts";
import { keepFileTheme } from "../theme/keep.ts";
import { previewTheme } from "../theme/preview.ts";
import { ThemeFace } from "../theme/ThemeFace.tsx";
import { themeIn } from "../theme/themeFile.ts";

/** A theme file as the theme it holds (GEL-224): to try on and to keep.
 * `file` shows until its text is here, which it reads once it is in view,
 * and for good where the text is no theme. */
export function AttachmentTheme({
  attachmentId,
  file,
  download,
}: {
  attachmentId: string;
  file: ReactNode;
  download: ReactNode;
}) {
  const t = useT(themes);
  const { data: text } = useAttachmentText(attachmentId, false);
  const theme = useMemo(
    () => (text === undefined ? null : themeIn(text)),
    [text],
  );
  const busy = useAccountThemes(themesBusy);
  if (!theme) return file;
  return (
    <div
      className="lr-attachment-theme"
      role="group"
      aria-label={t("card.label", { name: theme.name })}
    >
      <ThemeFace theme={theme} />
      <div className="lr-attachment-text-actions">
        <button
          type="button"
          onClick={() => previewTheme({ kind: "file", theme })}
        >
          {t("action.tryOn")}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => void keepFileTheme(theme)}
        >
          {t("action.keep")}
        </button>
        {download}
      </div>
    </div>
  );
}
