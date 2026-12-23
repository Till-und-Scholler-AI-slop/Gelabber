// "Behalten": what was tried on becomes the theme of this device or of the
// account.

import { notify, notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { randomUuid } from "../lib/uuid.ts";
import { useAccountThemes } from "./account.ts";
import { chooseTheme, saveTheme } from "./device.ts";
import { MAX_THEMES, type ThemeDefinition } from "./model.ts";
import { themeTitle } from "./presets.ts";
import {
  closeDraft,
  endThemePreview,
  useThemePreview,
  type Preview,
} from "./preview.ts";

/** Saves a copy of a theme from a file and applies it. Always a new theme:
 * one kept from the same file before may have been edited since. */
export async function keepFileTheme(theme: ThemeDefinition): Promise<void> {
  if (useAccountThemes.getState().doc.customThemes.length >= MAX_THEMES) {
    notifyError(new Error(translate(themes, "error.tooMany")));
    return;
  }
  const before = useThemePreview.getState().preview;
  if (await saveTheme({ ...theme, id: `custom-${randomUuid()}` }))
    kept(before, translate(themes, "notice.applied", { name: theme.name }));
  else notKept();
}

/** Keeps the theme tried on. */
export async function keepPreview(): Promise<void> {
  const { preview, draft } = useThemePreview.getState();
  if (preview?.kind === "file") return keepFileTheme(preview.theme);
  if (preview?.kind === "listed") {
    const { doc } = useAccountThemes.getState();
    const name = themeTitle(preview.id, doc);
    if (await chooseTheme(preview.id, doc))
      kept(preview, translate(themes, "notice.applied", { name }));
    else notKept();
  } else if (preview && draft) {
    if (await saveTheme(draft.theme)) {
      closeDraft();
      kept(preview, translate(themes, "notice.saved"));
    } else notKept();
  }
}

/** Another theme tried on while this one was saved stays on. */
function kept(before: Preview | null, message: string): void {
  if (useThemePreview.getState().preview === before) endThemePreview();
  notify(message);
}

function notKept(): void {
  notifyError(
    new Error(
      useAccountThemes.getState().error || translate(common, "notSaved"),
    ),
  );
}
