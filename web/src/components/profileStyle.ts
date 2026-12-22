import type { CSSProperties } from "react";

import { isUploadedBanner, safeColor } from "../auth/rules.ts";
import type { Member, ServerProfile } from "../servers/types.ts";
import type {
  AvatarDecoration,
  AvatarFrameFields,
  ProfileCard,
  PublicProfile,
} from "../auth/types.ts";
import type { CardPerson } from "./ProfileCard.tsx";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** Each decoration's name, read in the language shown at that moment. */
export const DECORATION_LABEL: Record<AvatarDecoration, string> = {
  get ring() {
    return translate(shell, "decoration.ring");
  },
  get glow() {
    return translate(shell, "decoration.glow");
  },
  get rainbow() {
    return translate(shell, "decoration.rainbow");
  },
  get stars() {
    return translate(shell, "decoration.stars");
  },
};

export function isDecoration(value: unknown): value is AvatarDecoration {
  return typeof value === "string" && value in DECORATION_LABEL;
}

/** CSS custom property for someone's accent color, if they set one. */
export function accentStyle(
  accent: string | null | undefined,
): CSSProperties | undefined {
  const color = safeColor(accent);
  return color ? ({ "--profile-accent": color } as CSSProperties) : undefined;
}

/** The frame of each of `people` who has one, by id (GEL-335). */
export function avatarFrames(
  people: Iterable<readonly [id: string, person: AvatarFrameFields]>,
): Map<string, AvatarFrameFields> {
  const frames = new Map<string, AvatarFrameFields>();
  for (const [id, { avatar_decoration, accent_color }] of people)
    if (isDecoration(avatar_decoration))
      frames.set(id, { avatar_decoration, accent_color: accent_color ?? null });
  return frames;
}

/**
 * What the card's banner strip shows: the uploaded image, else the banner
 * color, else the accent color, else the theme default (`null`). Only an
 * upload path the API serves itself becomes an image, like `safeColor` for
 * colors: a second bolt behind the server's check.
 */
export function bannerOf(
  card: ProfileCard,
): { image: string } | { color: string } | null {
  const image = card.banner_url?.trim();
  if (image && isUploadedBanner(image)) return { image };
  const color = safeColor(card.banner_color) ?? safeColor(card.accent_color);
  return color ? { color } : null;
}

/**
 * What a card shows for `userId`: the parts already known (member row, DM
 * peer), overlaid by the fetched card once it is there. A cached card of
 * someone else (the dialog switched people) is ignored.
 */
export function withCard(
  known: CardPerson,
  card: PublicProfile | undefined,
  userId: string,
): CardPerson {
  return card?.id === userId ? { ...known, ...card } : known;
}

/**
 * `person`'s card as the server shows it (GEL-94): what they set there in
 * place of the account's values, `null` when they set nothing. The member
 * row knows the picture before `profile`, which their card brings, is there.
 */
export function inServer(
  person: CardPerson,
  member: Pick<Member, "nickname" | "server_avatar_url">,
  profile: ServerProfile | null | undefined,
): CardPerson | null {
  const { banner_url, bio, pronouns } = profile ?? {};
  const avatar_url = member.server_avatar_url;
  if (![member.nickname, avatar_url, banner_url, bio, pronouns].some(Boolean))
    return null;
  return {
    ...person,
    avatar_url: avatar_url ?? person.avatar_url,
    banner_url: banner_url ?? person.banner_url,
    bio: bio ?? person.bio,
    pronouns: pronouns ?? person.pronouns,
  };
}
