import { create } from "zustand";
import { api, ApiError } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { BUILTIN_THEMES } from "./presets.ts";
import {
  DEFAULT_SYSTEM,
  isCustomId,
  isTheme,
  MAX_THEMES,
  modeOf,
  parseThemeDocument,
  type SystemPair,
  type ThemeDefinition,
  type ThemeDocument,
  type ThemeMode,
} from "./model.ts";
import { loadThemePreference } from "./theme.ts";
import type { Gateway } from "../ws/client.ts";

type Operation =
  | { kind: "apply"; id: string }
  /** `keepActive`: only stored, while this device shows a theme of its own. */
  | { kind: "save"; theme: ThemeDefinition; keepActive?: boolean }
  | { kind: "system"; system: SystemPair }
  | { kind: "serverAccents"; on: boolean }
  | { kind: "delete"; id: string };
type State = {
  owner: string | null;
  doc: ThemeDocument;
  pending: Operation | null;
  status: "loading" | "ready" | "saving" | "error" | "conflict";
  error: string;
};
const PATH = "/me/themes/v2";
const parse = (v: unknown) => parseThemeDocument(v, BUILTIN_THEMES);
const initial = (): ThemeDocument => ({
  version: 2,
  revision: 0,
  active: loadThemePreference(),
  system: DEFAULT_SYSTEM,
  useServerAccents: true,
  customThemes: [],
});
export const useAccountThemes = create<State>(() => ({
  owner: null,
  doc: initial(),
  pending: null,
  status: "loading",
  error: "",
}));
/** Whether a change has to wait: `changeTheme` would refuse it. */
export const themesBusy = ({ status, pending }: State): boolean =>
  pending !== null ||
  status === "saving" ||
  status === "loading" ||
  status === "error";
let generation = 0;
let readId = 0;
let busy = false;
/** The newest revision the gateway told of (`th`). */
let announced = 0;
const key = (owner: string) => `gelabber.themes.v1:${owner}`;
/** A sending mark older than this belongs to a tab that went away mid-save. */
const SENDING_STALE_MS = 30_000;
function validOperation(v: unknown): v is Operation {
  if (!v || typeof v !== "object" || !("kind" in v)) return false;
  if (v.kind === "save")
    return "theme" in v && isTheme(v.theme) && isCustomId(v.theme.id);
  // Its ids are checked against the document it is applied to.
  if (v.kind === "system") return "system" in v && !!v.system;
  if (v.kind === "serverAccents") return "on" in v && typeof v.on === "boolean";
  return (
    (v.kind === "apply" || v.kind === "delete") &&
    "id" in v &&
    typeof v.id === "string"
  );
}
/** `sending`: when the PUT went out, so another tab does not adopt it while
 * it is in flight. */
function cache(sending = false): void {
  const s = useAccountThemes.getState();
  if (!s.owner) return;
  try {
    localStorage.setItem(
      key(s.owner),
      JSON.stringify({
        doc: s.doc,
        pending: s.pending,
        ...(sending ? { sending: Date.now() } : {}),
      }),
    );
  } catch {
    /* Memory state still works. */
  }
}
export function bindThemeAccount(owner: string | null): void {
  if (useAccountThemes.getState().owner === owner) return;
  generation++;
  readId++;
  busy = false;
  announced = 0;
  let doc = initial();
  let pending: Operation | null = null;
  if (owner) {
    try {
      const saved: unknown = JSON.parse(
        localStorage.getItem(key(owner)) ?? "null",
      );
      if (
        saved &&
        typeof saved === "object" &&
        "doc" in saved &&
        parse(saved.doc)
      ) {
        doc = parse(saved.doc) ?? doc;
        // A save still marked as sending after a while never finished: the
        // tab closed or switched account, so this one takes the change over.
        const sending =
          "sending" in saved &&
          typeof saved.sending === "number" &&
          Date.now() - saved.sending < SENDING_STALE_MS;
        if ("pending" in saved && validOperation(saved.pending) && !sending)
          pending = saved.pending;
      }
    } catch {
      /* Corrupt/blocked cache falls back to server. */
    }
  }
  useAccountThemes.setState({
    owner,
    doc,
    pending,
    status: pending ? "error" : "loading",
    error: pending ? translate(themes, "error.notSynced") : "",
  });
  if (!owner && typeof document !== "undefined") {
    try {
      localStorage.removeItem("gelabber.theme.paint");
    } catch {
      /* optional cache */
    }
  }
}
function applyOperation(doc: ThemeDocument, op: Operation): ThemeDocument {
  let next = { ...doc, customThemes: [...doc.customThemes] };
  if (op.kind === "save") {
    next.customThemes = next.customThemes.filter((t) => t.id !== op.theme.id);
    if (next.customThemes.length >= MAX_THEMES)
      throw new Error(translate(themes, "error.tooMany"));
    next.customThemes.push(op.theme);
    if (!op.keepActive) next.active = op.theme.id;
  } else if (op.kind === "delete") {
    next.customThemes = next.customThemes.filter((t) => t.id !== op.id);
    if (next.active === op.id) next.active = "dark";
  } else if (op.kind === "system") next.system = op.system;
  else if (op.kind === "serverAccents") next.useServerAccents = op.on;
  else next = { ...next, active: op.id };
  if (op.kind === "save" || op.kind === "delete") {
    // A theme "System" shows is gone, or changed its mode.
    const all = [...BUILTIN_THEMES, ...next.customThemes];
    const kept = (mode: ThemeMode) =>
      modeOf(next.system[mode], all) === mode
        ? next.system[mode]
        : DEFAULT_SYSTEM[mode];
    next.system = { light: kept("light"), dark: kept("dark") };
  }
  const valid = parse(next);
  if (!valid) throw new Error(translate(themes, "error.unavailable"));
  return valid;
}
export async function syncThemes(): Promise<void> {
  const before = useAccountThemes.getState();
  if (!before.owner || busy) return;
  if (before.pending) {
    // An unsynced change (offline, or restored from the cache) goes out on
    // the next sync; a conflict waits for the user's choice.
    if (before.status === "error") await sendPending(true);
    return;
  }
  const stamp = generation;
  const request = ++readId;
  try {
    const remote = parse(await api<unknown>(PATH));
    if (
      stamp !== generation ||
      request !== readId ||
      useAccountThemes.getState().pending
    )
      return;
    if (!remote) throw new Error(translate(themes, "error.serverFormat"));
    if (remote.revision === 0) {
      // Import the old device preference only for an account without theme settings.
      useAccountThemes.setState({
        doc: { ...remote, active: before.doc.active },
        status: "ready",
      });
      await change({ kind: "apply", id: before.doc.active }, true);
    } else {
      useAccountThemes.setState({ doc: remote, status: "ready", error: "" });
      cache();
    }
  } catch {
    if (stamp === generation && request === readId)
      useAccountThemes.setState({
        status: "error",
        error: translate(themes, "error.loadFailed"),
      });
  }
}
export function changeTheme(op: Operation): Promise<boolean> {
  return change(op, false);
}
/** `importing`: the first write of a fresh account, which another tab may
 * have done already. */
async function change(op: Operation, importing: boolean): Promise<boolean> {
  const s = useAccountThemes.getState();
  if (
    !s.owner ||
    busy ||
    s.pending ||
    s.status === "loading" ||
    s.status === "error"
  )
    return false;
  try {
    const next = applyOperation(s.doc, op);
    readId++;
    useAccountThemes.setState({ doc: next, pending: op });
    await sendPending(false, importing);
    return true; // Accepted locally; failed sync remains visible and retryable.
  } catch (error) {
    useAccountThemes.setState({
      error:
        error instanceof Error
          ? error.message
          : translate(themes, "error.saveFailed"),
    });
    return false;
  }
}
async function sendPending(refresh: boolean, importing = false): Promise<void> {
  const s = useAccountThemes.getState();
  if (!s.owner || !s.pending || busy) return;
  const stamp = generation;
  let reread = false;
  busy = true;
  readId++;
  useAccountThemes.setState({ status: "saving", error: "" });
  cache(true);
  try {
    let next = s.doc;
    if (refresh) {
      const remote = parse(await api<unknown>(PATH));
      if (stamp !== generation) return;
      if (!remote) throw new Error(translate(themes, "error.unknownFormat"));
      next = applyOperation(remote, s.pending);
    }
    const saved = parse(
      await api<unknown>(PATH, { method: "PUT", body: next }),
    );
    if (stamp !== generation) return;
    if (!saved) throw new Error(translate(themes, "error.unknownFormat"));
    useAccountThemes.setState({
      doc: saved,
      pending: null,
      status: "ready",
      error: "",
    });
    cache();
  } catch (error) {
    if (stamp !== generation) return;
    const conflict = error instanceof ApiError && error.status === 409;
    if (conflict && importing) {
      // Another tab or device set the account up first: take its state.
      reread = true;
      useAccountThemes.setState({ pending: null, status: "loading" });
    } else
      useAccountThemes.setState({
        status: conflict ? "conflict" : "error",
        error: conflict
          ? translate(themes, "error.conflict")
          : translate(themes, "error.offline"),
      });
    cache();
  } finally {
    if (stamp === generation) busy = false;
  }
  if (reread) await syncThemes();
  else if (stamp === generation) await catchUp();
}
/** The gateway said that the account's themes are at `revision` now. */
export async function themesAnnounced(revision: number): Promise<void> {
  announced = Math.max(announced, revision);
  await catchUp();
}
/** Reads the themes again when another device changed them. The own change is
 * announced here too, often before its answer: `sendPending` ends here. */
async function catchUp(): Promise<void> {
  const { pending, doc } = useAccountThemes.getState();
  if (!busy && !pending && doc.revision < announced) await syncThemes();
}
/** Follows the changes of the account's other devices. A `th` sent while the
 * socket was down reached nobody here, so a reconnect reads the themes again. */
export function followThemes(
  gateway: Pick<Gateway, "onAccount" | "onCaughtUp" | "onResync">,
): () => void {
  const refresh = () => void syncThemes();
  const off = [
    gateway.onAccount((frame) => {
      if (frame.op === "th") void themesAnnounced(frame.n);
    }),
    gateway.onCaughtUp(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}
export async function retryThemes(): Promise<void> {
  if (useAccountThemes.getState().pending) await sendPending(true);
  else await syncThemes();
}
export async function discardPendingTheme(): Promise<void> {
  if (busy) return;
  useAccountThemes.setState({ pending: null, status: "loading", error: "" });
  cache();
  await syncThemes();
}
