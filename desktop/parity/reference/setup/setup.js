// The setup page as the desktop app draws it (desktop/ui/src/setup.rs), in
// the sign-in pages' frame, only to be looked at: nothing on it acts. Opened
// via "Instanz wechseln" (Ctrl+Shift+S or the user menu), it carries the
// current instance in ?server= and offers the way back to it; ?error= says
// why the last check failed in words and ?detail= what the system said.
// Where the app installs updates itself, it shows their state.
const input = document.getElementById("server");
const note = document.getElementById("server-note");
const detail = document.getElementById("detail");
const back = document.getElementById("back");
const GUIDANCE = note.textContent.trim();

function showError(message, why) {
  input.setAttribute("aria-invalid", message ? "true" : "false");
  note.textContent = message || GUIDANCE;
  note.classList.toggle("error", Boolean(message));
  note.setAttribute("role", message ? "alert" : "none");
  detail.textContent = why ? `Details: ${why}` : "";
  detail.hidden = !why;
}

const params = new URLSearchParams(location.search);
const current = params.get("server");
const failure = params.get("error");
if (current) {
  input.value = current;
  back.querySelector("span").textContent = new URL(current).host;
  back.hidden = false;
  if (!failure) document.getElementById("title").textContent = "Instanz wechseln";
}
if (failure) {
  showError(failure, params.get("detail"));
  back.firstChild.textContent = "Erneut verbinden mit ";
}

const updates = document.getElementById("updates");
const action = document.getElementById("update-action");
const updateStatus = document.getElementById("update-status");
const progress = document.getElementById("update-progress");

// An install at work: its line (the notice's) and how far the download is.
function installing(state) {
  if (state.phase === "installing") return ["Update wird installiert, Gelabber startet neu …", 1];
  if (state.phase !== "downloading") return null;
  const share = state.total ? state.downloaded / state.total : null;
  const percent = share === null ? "" : ` ${Math.floor(100 * share)} %`;
  return [`Update wird geladen …${percent}`, share];
}

function showUpdates(state) {
  let line = `Installiert: ${state.current}.`;
  if (state.phase === "checking") line += " Suche läuft …";
  else if (state.available) line += ` Verfügbar: ${state.available}.`;
  else if (state.lastCheck && !state.error) line += " Das ist die neueste Version.";
  if (state.error) line += ` Letzte Suche: ${state.error}`;
  const work = installing(state);
  updateStatus.textContent = work ? work[0] : line;
  progress.hidden = work?.[1] == null;
  progress.firstElementChild.style.width = `${100 * Math.min(1, work?.[1] ?? 0)}%`;
  const installable = Boolean(state.available);
  action.textContent = work
    ? "Wird installiert…"
    : installable
      ? "Update installieren"
      : "Nach Updates suchen";
  action.className = installable ? "secondary" : "ghost";
  action.disabled = Boolean(work);
}

window.__TAURI_INTERNALS__.invoke("update_state").then((state) => {
  // Linux and the tarball: a package manager or the user updates the app.
  if (!state.supported) return;
  showUpdates(state);
  updates.hidden = false;
}, () => {});
