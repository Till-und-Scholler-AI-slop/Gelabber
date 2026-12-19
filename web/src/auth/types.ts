import type { Locale } from "../i18n/locale.ts";

export type AvatarDecoration = "ring" | "glow" | "rainbow" | "stars";

/**
 * Optional profile card fields (`ProfileCard` in `backend/api/src/auth/user.rs`).
 * `null` or absent means "not set"; the card falls back to its defaults.
 */
export type ProfileCard = {
  bio?: string | null;
  pronouns?: string | null;
  status_text?: string | null;
  /** `#rrggbb`. */
  accent_color?: string | null;
  /** `#rrggbb`, shown when there is no banner image. */
  banner_color?: string | null;
  /** An uploaded banner (`/api/banners/…`). */
  banner_url?: string | null;
  avatar_decoration?: AvatarDecoration | null;
};

export type User = ProfileCard & {
  id: string;
  email: string;
  name: string;
  /** Unique, without the `@` it is shown with (GEL-269). */
  username: string;
  /** `false`: generated; its owner is asked once to pick or keep it. */
  username_chosen: boolean;
  avatar_url: string | null;
  created_at: string;
  /** The account's language: the interface, push texts and mail. */
  locale: Locale;
};

/** `GET /api/users/{id}`: another member's card, without the e-mail. */
export type PublicProfile = ProfileCard & {
  id: string;
  name: string;
  username: string;
  avatar_url: string | null;
  created_at: string;
  /** Its owner deactivated the account (GEL-287); absent before v0.22. */
  deactivated?: boolean;
};

export type SessionResponse = {
  user: User | null;
  csrf_token: string;
  /** An instance operator, who may open "Betrieb" (v0.10). */
  operator?: boolean;
  /** The server takes polls (GEL-90). Absent from a server before v0.23,
   * remove in v0.24. */
  polls?: boolean;
};

/**
 * What a sign-in answers for an account with two-factor sign-in (GEL-258):
 * nobody is signed in until `ticket` is sent with a code.
 */
export type CodeRequired = {
  mfa_required: true;
  ticket: string;
  /** The account has a passkey, which may stand in for the code (GEL-262).
   * Absent from a server before v0.22, remove in v0.23. */
  passkey?: boolean;
};

/** What a sign-in comes to: the account, or the step that asks for a code. */
export type SignInResult = User | CodeRequired;

/**
 * `POST /api/auth/register` while the server sends account mail: nobody is
 * signed in until the mailed link is opened.
 */
export type VerificationSentResponse = {
  user: null;
  csrf_token: string;
  verification_sent: true;
};

export type LogoutResponse = {
  csrf_token: string;
};

export type ProfilePatch = {
  name?: string;
  username?: string;
  username_chosen?: true;
  /** Empty string clears the avatar. */
  avatar_url?: string;
  /** Empty strings clear the card fields below. */
  bio?: string;
  pronouns?: string;
  status_text?: string;
  accent_color?: string;
  banner_color?: string;
  /** Only `""` (remove) or the current upload. */
  banner_url?: string;
  avatar_decoration?: AvatarDecoration | "";
};

/** A sign-in provider the instance offers (`GET /api/auth/providers`). */
export type AuthProvider = {
  /** Its route segment, e.g. `"google"`. */
  id: string;
  /** Shown on buttons and in "Sicherheit", e.g. `"Google"`. */
  name: string;
};

/** `GET /api/auth/methods`: how the signed-in account can sign in. */
export type SignInMethods = {
  /** Whether the account has a password. */
  password: boolean;
  providers: (AuthProvider & {
    /** `false`: the operator turned it off; it can still be disconnected. */
    configured: boolean;
    connected: { email: string; since: string } | null;
  })[];
  /** Two-factor sign-in (GEL-258). Absent from a server before v0.22,
   * remove in v0.23. */
  two_factor?: {
    /** Whether the server can set it up. */
    available: boolean;
    /** When it was turned on; `null` while it is off. */
    since: string | null;
    recovery_codes_left: number;
  };
  /** Passkeys and security keys (GEL-262). Absent from a server before
   * v0.22, remove in v0.23. */
  passkeys?: {
    /** Whether the server can use them (it knows its public address). */
    available: boolean;
    /** Oldest first. */
    registered: Passkey[];
  };
};

/** A passkey or security key the account signs in with (GEL-262). */
export type Passkey = {
  id: string;
  name: string;
  created_at: string;
  last_used_at: string | null;
};

/** The confirmation a passkey change asks for (GEL-262): a code of the
 * authenticator app while two-factor sign-in is on, else the password. */
export type StepUp = { current_password?: string; code?: string };

/** `POST /api/auth/totp/setup`: what the authenticator app needs. */
export type AuthenticatorSetup = {
  /** Base32, for typing into the app. */
  secret: string;
  /** The `otpauth://` address the QR code holds. */
  uri: string;
};

/** `POST /api/auth/oidc/{provider}/start`, web variant. */
export type OidcStartBody = {
  purpose: "sign_in" | "link";
  /** Where to continue after signing in; the API drops unsafe targets. */
  redirect?: string;
  /** `link` only, required when the account has a password. */
  current_password?: string;
  /** A beta invitation's code, which admits a new account. */
  invitation?: string;
  /** Restores a deactivated account by signing in (GEL-287). */
  restore?: true;
};

/** `POST /api/auth/oidc/pending`: a first sign-in waiting for its name. */
export type OidcPending = {
  provider: AuthProvider;
  email: string;
  /** The provider's name for the person, a suggestion. */
  name: string | null;
};

/** `POST /api/auth/oidc/complete`: the new account, signed in, or the code
 * of the account the sign-in turned out to belong to. */
export type OidcCompleteResponse = (
  (SessionResponse & { user: User }) | CodeRequired
) & {
  /** Where the sign-in was headed, e.g. an invite. */
  redirect: string | null;
};
