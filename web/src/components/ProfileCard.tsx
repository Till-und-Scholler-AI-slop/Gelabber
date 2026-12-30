import { useState, type CSSProperties, type ReactNode } from "react";

import { AVATAR_TARGET } from "../auth/avatarImage.ts";
import { animatedAvatarUrl, isStoredAvatar } from "../auth/avatarUrl.ts";
import { safeColor } from "../auth/rules.ts";
import type { ProfileCard as CardFields } from "../auth/types.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import { nameStyle, type NameStyle } from "../people/nameStyle.ts";
import type { ProfileBadge } from "../profile/badges.ts";
import { cardFrame, profileEffect, tintedCard } from "../profile/cardStyle.ts";
import { statusLine } from "../profile/status.ts";
import { copyText } from "../servers/clipboard.ts";
import { useShownTheme } from "../theme/theme.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { BotLabel } from "./BotLabel.tsx";
import { Avatar } from "./Avatar.tsx";
import { AvatarFrame } from "./AvatarFrame.tsx";
import { CardEffect } from "./CardEffect.tsx";
import { ImageLightbox } from "./ImageLightbox.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import { ProfileBadges } from "./ProfileBadges.tsx";
import { accentStyle, bannerOf } from "./profileStyle.ts";
import { ServerTagChip } from "./ServerTagChip.tsx";
import { StyledName } from "./StyledName.tsx";
import { notify } from "./toasts.ts";
import { Badge } from "./ui/Badge.tsx";
import { CopyIconButton } from "./ui/CopyButton.tsx";
import { presenceLabel } from "./userPresence.ts";
import "./profileCard.css";

export type CardPerson = CardFields & {
  name: string;
  /** Absent until the card of a DM peer has loaded. */
  username?: string;
  avatar_url: string | null;
  /** A bot (GEL-292). */
  bot?: boolean;
  /** Deactivated by its owner (GEL-287): said in place of the presence. */
  deactivated?: boolean;
};

/**
 * The profile card: banner, decorated avatar, name, username, pronouns, status text
 * and "Über mich". Used for members, DM peers and the profile page preview,
 * so all of them look the same in the browser, the PWA and the desktop app.
 * Outside the preview an uploaded picture opens in the image viewer at its
 * stored size (GEL-332); initials and links to other sites do not. An
 * animated picture plays on the card and in the viewer (GEL-330), unless
 * motion is reduced; so does the profile effect, once, on an open card
 * (GEL-335).
 */
export function ProfileCardView({
  id,
  person,
  shownName,
  nameStyle: style = nameStyle(person),
  presence,
  badges = [],
  serverProfile = false,
  preview = false,
  editor,
  onLeave,
  children,
}: {
  /** The account id, which picks the initials' tint. */
  id: string;
  person: CardPerson;
  /** The name the viewer sees for them where it is not the account's: the
   * viewer's nickname for them (GEL-313) or, in a server, theirs there
   * (GEL-91). The title, with the account's name beneath it. */
  shownName?: string | undefined;
  /** How the name is drawn where it is not by their own style: in a
   * server, by their roles there (GEL-82). */
  nameStyle?: NameStyle;
  /** What `badgesOf` says of them (GEL-106). */
  badges?: readonly ProfileBadge[];
  /** `person` shows values they set for the server it is open in (GEL-94):
   * the card says so. */
  serverProfile?: boolean;
  /** Of a form not saved yet: nothing to copy, and its effect rests. */
  preview?: boolean;
  /** The card's parts as fields, in their places (ProfileForm). */
  editor?: {
    banner: ReactNode;
    /** Around the drawn picture. */
    avatar: (shown: ReactNode) => ReactNode;
    name: ReactNode;
    pronouns: ReactNode;
    status: ReactNode;
    about: ReactNode;
  };
  /** A server tag was clicked (GEL-98): the dialog the card is on closes
   * for the listing card. */
  onLeave?: (() => void) | undefined;
  presence?: PresenceStatus | undefined;
  children?: ReactNode;
}) {
  const t = useT(members);
  const banner = bannerOf(person);
  const [failedBanner, setFailedBanner] = useState<string | null>(null);
  const image = banner && "image" in banner ? banner.image : null;
  const showImage = image !== null && failedBanner !== image;
  const color =
    banner && "color" in banner
      ? banner.color
      : (safeColor(person.banner_color) ?? safeColor(person.accent_color));
  const [enlarged, setEnlarged] = useState(false);
  const reducedMotion = useReducedMotion();
  const opens =
    !preview && person.avatar_url && isStoredAvatar(person.avatar_url)
      ? person.avatar_url
      : null;
  // Up to 512 pixels, as uploaded: the viewer measures it once loaded.
  const animation = opens && !reducedMotion ? animatedAvatarUrl(opens) : null;
  // A bot has no presence.
  const avatar =
    presence && !person.bot ? (
      <PresenceAvatar
        id={id}
        name={person.name}
        url={person.avatar_url}
        status={presence}
        size="lg"
        decoration={person.avatar_decoration}
        accent={person.accent_color}
        animate="always"
      />
    ) : (
      <AvatarFrame
        decoration={person.avatar_decoration}
        accent={person.accent_color}
      >
        <Avatar
          id={id}
          name={person.name}
          url={person.avatar_url}
          size="lg"
          animate="always"
        />
      </AvatarFrame>
    );

  const { theme, saturation } = useShownTheme();
  const tint = person.card_tinted
    ? tintedCard(theme, person.accent_color, style.paint, saturation)
    : null;
  const frame = cardFrame(person.card_frame);
  const effect = profileEffect(person.profile_effect);

  return (
    <div
      className={`profile-card${frame ? ` profile-card--${frame}` : ""}`}
      style={
        {
          ...accentStyle(person.accent_color),
          ...(tint
            ? { "--card-bg": tint.background, "--card-border": tint.border }
            : {}),
        } as CSSProperties
      }
    >
      <div
        className="profile-card__banner"
        style={color ? { background: color } : undefined}
      >
        {showImage ? (
          <img src={image} alt="" onError={() => setFailedBanner(image)} />
        ) : null}
        {editor?.banner}
      </div>
      {effect ? (
        <CardEffect effect={effect} plays={!preview && !reducedMotion} />
      ) : null}
      <div className="profile-card__avatar">
        {opens ? (
          <button
            type="button"
            className="profile-card__avatar-open"
            aria-label={t("card.avatar.open", { name: person.name })}
            onClick={() => setEnlarged(true)}
          >
            {avatar}
          </button>
        ) : (
          (editor?.avatar(avatar) ?? avatar)
        )}
      </div>
      {opens && enlarged ? (
        <ImageLightbox
          image={{
            id: opens,
            src: animation ?? opens,
            filename: t("card.avatar.title", { name: person.name }),
            ...(animation
              ? {}
              : { width: AVATAR_TARGET.width, height: AVATAR_TARGET.height }),
          }}
          onClose={() => setEnlarged(false)}
        />
      ) : null}
      <div className="profile-card__body">
        {serverProfile ? (
          <Badge className="profile-card__server">
            {t("card.serverProfile")}
          </Badge>
        ) : null}
        {editor ? (
          <>
            <div className="profile-card__identity">
              <StyledName style={style}>{editor.name}</StyledName>
              {editor.pronouns}
              <ProfileBadges badges={badges} />
            </div>
            {editor.status}
            {editor.about}
          </>
        ) : (
          <>
            <div className="profile-card__identity">
              <h3>
                <StyledName style={style}>
                  {shownName ?? person.name}
                </StyledName>
                <BotLabel of={person} />
                {style.tag ? (
                  <ServerTagChip tag={style.tag} onOpen={onLeave} />
                ) : null}
              </h3>
              {shownName !== undefined ? (
                <p className="profile-card__account-name">{person.name}</p>
              ) : null}
              {person.username ? (
                <div className="profile-card__username">
                  <span>@{person.username}</span>
                  {preview ? null : <CopyUsername username={person.username} />}
                </div>
              ) : null}
              {person.pronouns ? (
                <p className="profile-card__pronouns">{person.pronouns}</p>
              ) : null}
              {person.deactivated ? (
                <p className="profile-card__presence">{t("deactivated")}</p>
              ) : presence && !person.bot ? (
                <p className="profile-card__presence">
                  {presenceLabel(presence)}
                </p>
              ) : null}
              <ProfileBadges badges={badges} />
            </div>
            {statusLine(person) ? (
              <p className="profile-card__status">{statusLine(person)}</p>
            ) : null}
            {person.bio ? (
              <section className="profile-card__about">
                <h4>{t("card.about")}</h4>
                <p>
                  <MessageContent content={person.bio} reading="profile" />
                </p>
              </section>
            ) : null}
          </>
        )}
        {children}
      </div>
    </div>
  );
}

/** Copies "lena", without the "@" (GEL-269). */
function CopyUsername({ username }: { username: string }) {
  const t = useT(members);
  return (
    <CopyIconButton
      label={t("card.copyUsername")}
      size="xs"
      onCopy={async () => {
        const done = await copyText(username);
        if (!done) notify(t("card.copyFailed"));
        return done;
      }}
    />
  );
}
