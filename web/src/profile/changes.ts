// A person's changed profile (GEL-278), as the server topic's `{"k":"m"}`
// and the account frame `pf` carry it, into every cache that shows it.

import type { QueryClient } from "@tanstack/react-query";

import {
  absentOr,
  record,
  reportMalformed,
  text,
  textOrNull,
} from "../api/shapes.ts";
import { useProfileWrites } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import type { AvatarDecoration, NameFont } from "../auth/types.ts";
import { isDecoration } from "../components/profileStyle.ts";
import { directoryKeys } from "../discover/queries.ts";
import { applyPeerProfile } from "../dms/queries.ts";
import { applyFriendProfile } from "../friends/queries.ts";
import { applyAuthorProfile } from "../messages/queries.ts";
import { nameFont } from "../people/nameStyle.ts";
import { serverTag, type ServerTag } from "../people/serverTag.ts";
import { paletteColor } from "../servers/roles.ts";
import { applyMemberProfile, serverKeys } from "../servers/queries.ts";
import type { PaletteColor } from "../servers/types.ts";
import { profileKeys } from "./queries.ts";

/** The parts of a profile that member rows, authors and DM peers show. */
export type ProfileChange = {
  user_id: string;
  name: string;
  username: string;
  avatar_url: string | null;
  status_text: string | null;
  status_emoji: string | null;
  accent_color: string | null;
  avatar_decoration: AvatarDecoration | null;
  /** Absent from a v0.28 server: none (remove in v0.30). */
  name_font: NameFont | null;
  name_color: PaletteColor | null;
  /** The server tag they wear (GEL-98). */
  tag: ServerTag | null;
};

/** The profile a frame carries, or `null` (reported once) for a shape this
 * client cannot show. A decoration, font, colour or tag it does not know
 * shows as none. */
export function parseProfileChange(raw: unknown): ProfileChange | null {
  if (
    !record(raw) ||
    !text(raw.user_id) ||
    raw.user_id.length === 0 ||
    !text(raw.name) ||
    !text(raw.username) ||
    !textOrNull(raw.avatar_url) ||
    !textOrNull(raw.status_text) ||
    !absentOr(raw.status_emoji, textOrNull) ||
    !textOrNull(raw.accent_color) ||
    !textOrNull(raw.avatar_decoration) ||
    !absentOr(raw.name_font, textOrNull) ||
    !absentOr(raw.name_color, textOrNull)
  ) {
    reportMalformed("profile", raw);
    return null;
  }
  return {
    user_id: raw.user_id,
    name: raw.name,
    username: raw.username,
    avatar_url: raw.avatar_url as string | null,
    status_text: raw.status_text as string | null,
    status_emoji: (raw.status_emoji as string | null | undefined) ?? null,
    accent_color: raw.accent_color as string | null,
    avatar_decoration: isDecoration(raw.avatar_decoration)
      ? raw.avatar_decoration
      : null,
    name_font: nameFont(raw.name_font as string | null | undefined),
    name_color: paletteColor(raw.name_color as string | null | undefined),
    tag: serverTag(raw.tag),
  };
}

/**
 * Shows `profile` wherever it is cached: the person's member rows, their
 * messages and replies, the DM with them and their row in the friend list.
 * The same profile comes from every shared server and from `pf`; applying
 * it again changes nothing. Their full card, in every server it was opened
 * in, holds more than the frame carries; it is read again, and so is
 * whether a server's blocked words flag their new name (GEL-154).
 */
export function applyProfileChanged(
  client: QueryClient,
  userId: string,
  generation: number,
  profile: ProfileChange,
): void {
  applyMemberProfile(client, userId, generation, profile);
  applyAuthorProfile(client, userId, generation, profile);
  applyPeerProfile(client, userId, generation, profile);
  applyFriendProfile(client, userId, generation, profile);
  void client.invalidateQueries({
    queryKey: profileKeys.detail(userId, generation, profile.user_id),
  });
  void client.invalidateQueries({
    queryKey: serverKeys.safety(userId, generation),
  });
}

/** Shows the profile an account frame `pf` carries: to your own sockets it
 * brings the end of your status too. */
export function applyProfileFrame(
  client: QueryClient,
  userId: string,
  generation: number,
  frame: { p: unknown; u?: unknown },
): void {
  const profile = parseProfileChange(frame.p);
  if (!profile) return;
  applyProfileChanged(client, userId, generation, profile);
  if (frame.u === null || text(frame.u)) {
    applyOwnProfile(profile, frame.u);
    // Your own tag may have changed: chosen on another device, or changed
    // or hidden by its server.
    void client.invalidateQueries({
      queryKey: directoryKeys.tag(userId, generation),
    });
  }
}

/** Your own account after an edit on any device or the end of its status
 * (GEL-111): only `pf` to your own sockets carries `until`, when the status
 * ends, so the server events leave the account alone. While this tab writes
 * the profile, the write's answer wins. */
function applyOwnProfile(profile: ProfileChange, until: string | null): void {
  const user = useSession.getState().user;
  if (user?.id !== profile.user_id || useProfileWrites.getState().pending > 0)
    return;
  useSession.setState({
    user: {
      ...user,
      name: profile.name,
      username: profile.username,
      avatar_url: profile.avatar_url,
      status_text: profile.status_text,
      status_emoji: profile.status_emoji,
      accent_color: profile.accent_color,
      avatar_decoration: profile.avatar_decoration,
      name_font: profile.name_font,
      name_color: profile.name_color,
      status_until: until,
    },
  });
}
