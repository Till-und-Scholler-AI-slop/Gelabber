import { useQuery } from "@tanstack/react-query";

import { ApiError } from "../api/client.ts";
import type { ConfirmRequest } from "../components/confirm.ts";
import { translate } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import type { DeviceSession } from "./devices.ts";
import { isOidcError, type OidcError } from "./rules.ts";
import { signInMethods } from "./session.ts";
import type { AuthProvider, Passkey, SignInMethods } from "./types.ts";

/** Where a provider flow started from Sicherheit comes back to. */
export const SECURITY_PATH = "/settings/security";

/** The query key of an account's sign-in methods (`GET /api/auth/methods`). */
export function signInMethodsKey(userId: string) {
  return ["auth", "methods", userId] as const;
}

/** How the signed-in account can sign in, for "Sicherheit". */
export function useSignInMethods(userId: string) {
  return useQuery({
    queryKey: signInMethodsKey(userId),
    queryFn: ({ signal }) => signInMethods(signal),
  });
}

/**
 * What a provider flow reported when it came back to `/settings/security`:
 * `?connected={provider}` or `?oidc_error={code}` from a link, and
 * `?set_password=1` or `?set_up_authenticator=1` from the fresh sign-in
 * "Passwort festlegen" or "Authenticator-App einrichten" asked for.
 */
export type SignInFeedback = {
  connected?: string;
  oidcError?: OidcError;
  /** Open "Passwort festlegen" again (GEL-80). */
  setPassword?: true;
  /** Open "Authenticator-App einrichten" again (GEL-258). */
  setUpAuthenticator?: true;
  /** Open "Passkey hinzufügen": back from a fresh sign-in, or sent here by
   * the desktop app (GEL-262). */
  addPasskey?: true;
};

export function signInFeedback(search: unknown): SignInFeedback {
  if (typeof search !== "object" || search === null) return {};
  const { connected, oidc_error } = search as Record<string, unknown>;
  const out: SignInFeedback = {};
  if (typeof connected === "string" && /^[a-z0-9_-]{1,32}$/.test(connected))
    out.connected = connected;
  if (isOidcError(oidc_error)) out.oidcError = oidc_error;
  if (backTo(search, "set_password")) out.setPassword = true;
  if (backTo(search, "set_up_authenticator")) out.setUpAuthenticator = true;
  if (backTo(search, "add_passkey")) out.addPasskey = true;
  return out;
}

/**
 * Where "Mit … bestätigen" in Passwort festlegen comes back to, so the
 * dialog opens again once the person has signed in afresh (GEL-80). Only
 * the marker travels; the password is typed after the return.
 */
export const SET_PASSWORD_RETURN = `${SECURITY_PATH}?set_password=1`;

/** The same for Authenticator-App einrichten (GEL-258). */
export const SET_UP_AUTHENTICATOR_RETURN = `${SECURITY_PATH}?set_up_authenticator=1`;

/** The same for Passkey hinzufügen (GEL-262); the desktop app opens it. */
export const ADD_PASSKEY_RETURN = `${SECURITY_PATH}?add_passkey=1`;

/**
 * Where "Mit … bestätigen" in the Konto löschen dialog comes back to, so
 * the dialog opens again once the person has signed in afresh (#519).
 */
export const DELETE_ACCOUNT_RETURN = `${SECURITY_PATH}?delete=1`;

/** Back from that sign-in, and it worked: open Konto löschen again. */
export function reopensDeletion(search: unknown): boolean {
  return backTo(search, "delete");
}

/** The same for Konto deaktivieren (GEL-287). */
export const DEACTIVATE_ACCOUNT_RETURN = `${SECURITY_PATH}?deactivate=1`;

export function reopensDeactivation(search: unknown): boolean {
  return backTo(search, "deactivate");
}

/** The same for E-Mail-Adresse ändern (GEL-273). */
export const CHANGE_EMAIL_RETURN = `${SECURITY_PATH}?change_email=1`;

/** Back from that sign-in, and it worked: open E-Mail-Adresse ändern again. */
export function reopensEmailChange(search: unknown): boolean {
  return backTo(search, "change_email");
}

/** Back from a fresh sign-in that worked, with the marker `key=1`. */
function backTo(
  search: unknown,
  key:
    | "delete"
    | "deactivate"
    | "set_password"
    | "set_up_authenticator"
    | "change_email"
    | "add_passkey",
): boolean {
  if (typeof search !== "object" || search === null) return false;
  const { [key]: reopen, oidc_error } = search as Record<string, unknown>;
  return (reopen === 1 || reopen === "1") && oidc_error === undefined;
}

/**
 * The address's search without what `signInFeedback`, `reopensDeletion`,
 * `reopensDeactivation`, `reopensEmailChange` and `reopensSignOut` read.
 */
export function withoutFeedback<T extends object>(search: T): T {
  const rest: Partial<Record<string, unknown>> = { ...search };
  delete rest.sign_out;
  delete rest.connected;
  delete rest.oidc_error;
  delete rest.delete;
  delete rest.deactivate;
  delete rest.change_email;
  delete rest.set_password;
  delete rest.set_up_authenticator;
  delete rest.add_passkey;
  return rest as T;
}

/**
 * How long a sign-in counts as fresh for the API: setting a first password
 * and deleting an account without one want a sign-in younger than this
 * (`REAUTH_WINDOW` in backend/api/src/auth/mod.rs).
 */
export const REAUTH_WINDOW_MS = 10 * 60_000;

/** Time left for typing before the API would refuse the sign-in as old. */
const TYPING_MS = 60_000;

/**
 * Whether this device's sign-in is too old for a step that wants a fresh
 * one, so the dialog asks for it before anything is typed (GEL-80). The
 * age is the current session's, from the device list; until that list is
 * known the answer is no, and the API's `reauth_required` still catches it.
 */
export function needsFreshSignIn(
  sessions: readonly DeviceSession[] | undefined,
  now: number,
): boolean {
  const current = sessions?.find((session) => session.current);
  if (!current) return false;
  const age = now - Date.parse(current.created_at);
  return Number.isFinite(age) && age >= REAUTH_WINDOW_MS - TYPING_MS;
}

/**
 * The provider a password-less account signs in with: named in the
 * Passwort row, and the one "Mit … bestätigen" signs in again through.
 */
export function signInProvider(methods: SignInMethods): AuthProvider | null {
  const connected = methods.providers.filter((p) => p.connected);
  const provider = connected.find((p) => p.configured) ?? connected[0] ?? null;
  return provider ? { id: provider.id, name: provider.name } : null;
}

/**
 * The rows an `oidc_error` shows on. The code does not say which provider
 * it came from; only a row that is not connected can have started a link,
 * and failing that the first row.
 */
export function oidcErrorRows(methods: SignInMethods): string[] {
  const open = methods.providers.filter((p) => !p.connected).map((p) => p.id);
  if (open.length > 0) return open;
  const first = methods.providers[0];
  return first ? [first.id] : [];
}

/**
 * A first password the API refused for an old sign-in: the dialog then
 * offers to sign in again through the provider.
 */
export function needsReauth(error: unknown): boolean {
  return error instanceof ApiError && error.code === "reauth_required";
}

/** Whether signing in and the steps that matter ask for a code (GEL-258). */
export function twoFactorOn(methods: SignInMethods): boolean {
  return typeof methods.two_factor?.since === "string";
}

/** The account's passkeys (GEL-262), oldest first. */
export function registeredPasskeys(methods: SignInMethods): Passkey[] {
  return methods.passkeys?.registered ?? [];
}

/** A way to sign in that "Trennen" or "Entfernen" would take away. */
export type SignInWay = { provider: string } | { passkey: string };

/**
 * Whether the account can still sign in once `removed` is gone: with its
 * password, another connected provider or another passkey (GEL-262). The
 * API refuses the rest (`password_required`, `last_sign_in_method`).
 */
export function keepsASignIn(
  methods: SignInMethods,
  removed: SignInWay,
): boolean {
  if (methods.password) return true;
  const provider = methods.providers.some(
    (p) => p.connected && !("provider" in removed && removed.provider === p.id),
  );
  const passkey = registeredPasskeys(methods).some(
    (p) => !("passkey" in removed && removed.passkey === p.id),
  );
  return provider || passkey;
}

/** The methods with a password set, after "Festlegen" succeeded. */
export function withPassword(
  methods: SignInMethods | undefined,
): SignInMethods | undefined {
  return methods ? { ...methods, password: true } : methods;
}

/** The question before "Trennen". */
export function disconnectConfirm(providerName: string): ConfirmRequest {
  const params = { provider: providerName };
  return {
    title: translate(
      settings,
      "security.signIn.disconnect.confirmTitle",
      params,
    ),
    message: translate(
      settings,
      "security.signIn.disconnect.confirmMessage",
      params,
    ),
    confirmLabel: translate(
      settings,
      "security.signIn.disconnect.confirmLabel",
    ),
  };
}

/**
 * Where "Mit … bestätigen" in a sign-out dialog of "Angemeldete Geräte"
 * comes back to, so that dialog opens again once the person has signed in
 * afresh (GEL-139): `others` for "Alle anderen Geräte abmelden", else the
 * id of the one device. Only the marker travels, never a password.
 */
export function signOutReturn(target: "others" | { id: string }): string {
  const marker = target === "others" ? "others" : target.id;
  return `${SECURITY_PATH}?sign_out=${encodeURIComponent(marker)}`;
}

const DEVICE_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * Back from that sign-in, and it worked: the sign-out dialog to open again,
 * `others` or a device id. A failed sign-in (`oidc_error`) opens none.
 */
export function reopensSignOut(search: unknown): string | null {
  if (typeof search !== "object" || search === null) return null;
  const { sign_out: marker, oidc_error } = search as Record<string, unknown>;
  if (oidc_error !== undefined || typeof marker !== "string") return null;
  return marker === "others" || DEVICE_ID.test(marker) ? marker : null;
}
