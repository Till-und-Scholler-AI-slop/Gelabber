import type { OwnPresence } from "../presence/mode.ts";
import type { AvatarDecoration } from "../auth/types.ts";
import { Avatar, type AvatarAnimate, type AvatarSize } from "./Avatar.tsx";
import { AvatarFrame } from "./AvatarFrame.tsx";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

export function PresenceAvatar({
  id,
  name,
  url,
  status,
  size = "sm",
  className = "",
  decoration,
  accent,
  decorative = false,
  animate,
  lazy,
}: {
  /** The account id; see `Avatar`. */
  id: string | null;
  name: string;
  url: string | null;
  /** `v`: you, invisible (#590); only your own avatar shows it. */
  status: OwnPresence;
  size?: AvatarSize;
  className?: string;
  decoration?: AvatarDecoration | null | undefined;
  accent?: string | null | undefined;
  /** The name is written right next to it: only the dot is read out. */
  decorative?: boolean;
  animate?: AvatarAnimate;
  /** See `Avatar`. */
  lazy?: boolean;
}) {
  const t = useT(shell);
  return (
    <span className={`gel-presence-avatar ${className}`}>
      <AvatarFrame decoration={decoration} accent={accent}>
        <Avatar
          id={id}
          name={name}
          url={url}
          size={size}
          decorative={decorative}
          animate={animate}
          lazy={lazy}
        />
      </AvatarFrame>
      <span
        className={`gel-presence-dot gel-presence-${status}`}
        title={t(`presence.${status}`)}
        aria-label={t(`presence.${status}`)}
      />
    </span>
  );
}
