// "Neu laden" of the installed app (GEL-283), which has no browser menu and
// no pull-to-refresh.

import { useVoice } from "../voice/session.ts";
import { confirmAction } from "./confirm.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** A reload ends a call: during one, it asks first. */
export async function mayReload(): Promise<boolean> {
  if (useVoice.getState().status !== "joined") return true;
  return confirmAction({
    title: translate(shell, "userPanel.reloadInCallTitle"),
    message: translate(shell, "userPanel.reloadInCallMessage"),
    confirmLabel: translate(shell, "userPanel.reload"),
  });
}
