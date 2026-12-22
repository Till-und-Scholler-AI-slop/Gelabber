import type { FriendPerson } from "../friends/types.ts";
import type { Locale } from "../i18n/locale.ts";
import type { ServerTag } from "../people/serverTag.ts";
import type { PaletteColor, ServerProfile } from "../servers/types.ts";

export type AvatarDecoration = "ring" | "glow" | "rainbow" | "stars";

/** What the card draws once behind its text when it opens (GEL-335). */
export type ProfileEffect = "shimmer" | "stars" | "confetti";

/** The card's own frame (GEL-335). */
export type CardFrame = "line" | "double" | "gradient";

/** How a person's name is set (GEL-82): Inter italic, weight 800 or 300.
 * None keeps the place's own face. */
export type NameFont = "italic" | "bold" | "light";

/** A person's own name style (GEL-82, GEL-98). Absent from a v0.28 server: none
 * (remove in v0.30). */
export type PersonNameStyle = {
  name_font?: NameFont | null;
  /** Drawn where no role colours the name: outside servers, and on a
   * server where none of their roles has a colour. */
  name_color?: PaletteColor | null;
  /** The server tag they wear. The session's own account has none:
   * `useOwnServerTag`. */
  tag?: ServerTag | null;
};

/**
 * Optional profile card fields (`ProfileCard` in `backend/api/src/auth/user.rs`).
 * `null` or absent means "not set"; the card falls back to its defaults.
 */
export type ProfileCard = {
  bio?: string | null;
  pronouns?: string | null;
  status_text?: string | null;
  /** One standard emoji shown before the status text (GEL-111). */
  status_emoji?: string | null;
  /** `#rrggbb`. */
  accent_color?: string | null;
  /** `#rrggbb`, shown when there is no banner image. */
  banner_color?: string | null;
  /** An uploaded banner (`/api/banners/…`). */
  banner_url?: string | null;
  avatar_decoration?: AvatarDecoration | null;
  /** This and the next two (GEL-335) are absent from a v0.28 server: none
   * (remove in v0.30). */
  profile_effect?: ProfileEffect | null;
  card_frame?: CardFrame | null;
  /** The accent colour is mixed into the card's colours. */
  card_tinted?: boolean;
} & PersonNameStyle;

/** What an avatar's frame is drawn from. */
export type AvatarFrameFields = Pick<
  ProfileCard,
  "avatar_decoration" | "accent_color"
>;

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
  /** When the status text and emoji end (GEL-111); `null` for never. */
  status_until?: string | null;
};

/** `GET /api/users/{id}`: another member's card, without the e-mail. */
export type PublicProfile = ProfileCard & {
  id: string;
  name: string;
  username: string;
  avatar_url: string | null;
  created_at: string;
  /** Its owner deactivated the account (GEL-287). */
  deactivated: boolean;
  /** The viewer may write to them: a DM exists, or the server would open
   * one or send a message request (GEL-320). */
  can_message: boolean;
  /** A friend request from the viewer by profile would not be refused
   * (GEL-320); false once they are friends. */
  can_friend: boolean;
  /** Since when the viewer and they are friends (GEL-102). It and the two
   * lists are absent from a v0.28 server (remove in v0.30). */
  friends_since?: string | null;
  mutual_servers?: SharedList<MutualServer>;
  mutual_friends?: SharedList<FriendPerson>;
  /** An instance operator who shows it (GEL-106). Absent from a v0.28
   * server (remove in v0.30). */
  operator?: boolean;
  /** What they show in the server the card was read for (GEL-94); null
   * without one, absent from a v0.28 server (remove in v0.30). */
  server_profile?: ServerProfile | null;
};

/** What a profile lists of the viewer's own (GEL-102): the first entries by
 * name and how many come after them. */
export type SharedList<T> = { items: T[]; more: number };

export type MutualServer = {
  id: string;
  name: string;
  icon_url: string | null;
};

export type SessionResponse = {
  user: User | null;
  csrf_token: string;
  /** An instance operator, who may open "Betrieb" (v0.10). */
  operator?: boolean;
};

/**
 * What a sign-in answers for an account with two-factor sign-in (GEL-258):
 * nobody is signed in until `ticket` is sent with a code.
 */
export type CodeRequired = {
  mfa_required: true;
  ticket: string;
  /** The account has a passkey, which may stand in for the code (GEL-262). */
  passkey: boolean;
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
  /** The status is one unit (GEL-111): sending any of these three replaces
   * all of them, and one left out counts as empty. */
  status_text?: string;
  /** One standard emoji, or `""` for none. */
  status_emoji?: string;
  /** When the status ends; `null` for never. */
  status_until?: string | null;
  accent_color?: string;
  banner_color?: string;
  /** Only `""` (remove) or the current upload. */
  banner_url?: string;
  avatar_decoration?: AvatarDecoration | "";
  profile_effect?: ProfileEffect | "";
  card_frame?: CardFrame | "";
  card_tinted?: boolean;
  name_font?: NameFont | "";
  name_color?: PaletteColor | "";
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
  /** Two-factor sign-in (GEL-258). */
  two_factor: {
    /** Whether the server can set it up. */
    available: boolean;
    /** When it was turned on; `null` while it is off. */
    since: string | null;
    recovery_codes_left: number;
  };
  /** Passkeys and security keys (GEL-262). */
  passkeys: {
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
