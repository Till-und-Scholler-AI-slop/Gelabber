// Addresses of avatars the API stores itself (`PUT /api/me/avatar`). Kept
// apart from rules.ts: every avatar on every page reads them.

const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
/** The file name of an animated avatar is a version-8 UUID (GEL-330,
 * `backend/api/src/avatars.rs` `UploadedAvatar`): its version digit is 8. */
const ANIMATED_FILE =
  "[0-9a-f]{8}-[0-9a-f]{4}-8[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12}";
const UPLOADED_AVATAR = new RegExp(`^/api/avatars/${UUID}/${UUID}$`, "i");
const ANIMATED_AVATAR = new RegExp(
  `^/api/avatars/${UUID}/${ANIMATED_FILE}$`,
  "i",
);

/** An avatar the API stores itself (`PUT /api/me/avatar`), not a link. Its
 * address serves a still, also for an animated one. */
export function isUploadedAvatar(url: string | null | undefined): boolean {
  return url != null && UPLOADED_AVATAR.test(url.trim());
}

const SERVER_AVATAR = new RegExp(
  `^/api/server-avatars/${UUID}/${UUID}/${UUID}$`,
  "i",
);

/** A still the API stores: an account's upload, or a member's picture in
 * one server (GEL-94, `/api/server-avatars/{server}/{user}/{file}`). */
export function isStoredAvatar(url: string | null | undefined): boolean {
  return isUploadedAvatar(url) || (url != null && SERVER_AVATAR.test(url));
}

/** The animation of an uploaded animated avatar (GEL-330), `null` for any
 * other address: `/api/avatars/{user}/{file}` plays at
 * `/api/avatars/{user}/{file}/animated` when `{file}` is a version-8 UUID. */
export function animatedAvatarUrl(url: string): string | null {
  return ANIMATED_AVATAR.test(url) ? `${url}/animated` : null;
}
