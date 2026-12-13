// "Neu laden" of the installed app (GEL-283), which has no browser menu and
// no pull-to-refresh.

import { allowLeave } from "../voice/callIntent.ts";
import { useVoice } from "../voice/session.ts";
import { confirmAction } from "./confirm.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** A reload interrupts a call (the tab joins it again, GEL-290): during
 * one, it asks first, and the browser then does not ask a second time. */
export async function mayReload(): Promise<boolean> {
  if (useVoice.getState().status !== "joined") return true;
  const confirmed = await confirmAction({
    title: translate(shell, "userPanel.reloadInCallTitle"),
    message: translate(shell, "userPanel.reloadInCallMessage"),
    confirmLabel: translate(shell, "userPanel.reload"),
  });
  if (confirmed) allowLeave();
  return confirmed;
}
