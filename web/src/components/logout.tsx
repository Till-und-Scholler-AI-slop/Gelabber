import { logout } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { hasDrafts } from "../messages/drafts.ts";
import { hasUnsent } from "../messages/pending.ts";
import { leaveVoice, useVoice } from "../voice/session.ts";
import { confirmAction } from "./confirm.ts";
import { hasOpenEdits } from "./editDrafts.ts";
import { Checkbox } from "./ui/Checkbox.tsx";

/** "Auf diesem Gerät nicht mehr fragen" was chosen (GEL-277). It skips only
 * the question before a sign-out that loses nothing. */
const SKIP_KEY = "gelabber.signOutUnasked";

function skipsQuestion(): boolean {
  try {
    return localStorage.getItem(SKIP_KEY) === "true";
  } catch {
    return false;
  }
}

function skipQuestion() {
  try {
    localStorage.setItem(SKIP_KEY, "true");
  } catch {
    /* Without storage it asks again next time. */
  }
}

/** What signing out now would end or lose, one sentence each. */
function losses(): string[] {
  const userId = useSession.getState().user?.id;
  const lost: string[] = [];
  if (useVoice.getState().status === "joined")
    lost.push(translate(shell, "logout.endsCall"));
  if (userId && (hasUnsent(userId) || hasDrafts(userId)))
    lost.push(translate(shell, "logout.losesUnsent"));
  if (hasOpenEdits()) lost.push(translate(shell, "logout.losesEdit"));
  return lost;
}

/** "Von Gelabber abmelden?" with what would be lost, or else with the
 * checkbox that ends the question on this device. */
async function mayLogOut(): Promise<boolean> {
  const lost = losses();
  if (lost.length === 0 && skipsQuestion()) return true;
  let skip = false;
  const confirmed = await confirmAction({
    title: translate(shell, "logout.title"),
    confirmLabel: translate(shell, "logout.confirm"),
    ...(lost.length > 0
      ? { message: lost.join(" ") }
      : {
          details: (
            <Checkbox
              label={translate(shell, "logout.dontAsk")}
              onChange={(event) => {
                skip = event.target.checked;
              }}
            />
          ),
        }),
  });
  if (confirmed && skip) skipQuestion();
  return confirmed;
}

/**
 * Signs this tab out once the question was answered. Resolves whether it
 * signed out; the caller then leaves for the login page.
 */
export async function logOut(): Promise<boolean> {
  if (!(await mayLogOut())) return false;
  // Store flips first, so the shell and guards react before the request
  // even leaves.
  leaveVoice();
  void logout();
  return true;
}
