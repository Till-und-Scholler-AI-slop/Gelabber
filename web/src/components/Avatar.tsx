import { useState, type CSSProperties } from "react";

import { initials, personTint } from "./initials.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

export type AvatarSize = "sm" | "md" | "lg" | "hero" | "room";

type AvatarProps = {
  /** The account id, which picks the initials' tint; `null` only where just
   * a name is known. */
  id: string | null;
  name: string;
  url: string | null;
  size?: AvatarSize;
  className?: string;
  /** The name is written right next to it: hide the picture from screen
   * readers instead of reading the name twice. */
  decorative?: boolean;
};

/** Image when there is a working URL, initials otherwise — never a broken image icon.
 *  Initials sit on one of the theme's tile tints, picked by the account id,
 *  so a person keeps one colour on every screen and through renames; where
 *  only a name is known, the name picks it. */
export function Avatar({
  id,
  name,
  url,
  size = "sm",
  className = "",
  decorative = false,
}: AvatarProps) {
  const t = useT(shell);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const showImage = url !== null && url.length > 0 && failedUrl !== url;

  return (
    <span
      className={`gel-avatar gel-avatar-${size} ${className}`}
      style={
        showImage
          ? undefined
          : ({ "--avatar-tint": personTint(id ?? name) } as CSSProperties)
      }
      aria-hidden={showImage && !decorative ? undefined : true}
    >
      {showImage ? (
        <img
          src={url}
          alt={decorative ? "" : t("avatar.alt", { name })}
          // Avatar URLs may point anywhere (#208); do not tell that host
          // which Gelabber page the viewer is on.
          referrerPolicy="no-referrer"
          onError={() => setFailedUrl(url)}
        />
      ) : (
        initials(name)
      )}
    </span>
  );
}
