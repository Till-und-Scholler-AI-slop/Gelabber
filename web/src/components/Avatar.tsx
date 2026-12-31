import { useEffect, useRef, useState, type CSSProperties } from "react";

import { animatedAvatarUrl, isStoredAvatar } from "../auth/avatarUrl.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { initials, personTint } from "./initials.ts";

/** The most pixels a first frame is drawn at: the edge of uploaded
 * avatars (`AVATAR_SIZE`). */
const FRAME_MAX = 256;

export type AvatarSize = "sm" | "md" | "lg" | "hero";

/** When an animated picture plays (GEL-330): under a mouse or pen pointer,
 * or `always` where it is the thing looked at (the open profile card, the
 * image viewer). Never under reduced motion. */
export type AvatarAnimate = "hover" | "always";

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
  /** Its tooltip, where the name is not written beside it. */
  title?: string;
  animate?: AvatarAnimate;
  /** An uploaded picture loads only once it comes near the view
   * (`latePicture`). */
  lazy?: boolean;
};

/**
 * What an avatar's address holds. An uploaded picture is a still, or an
 * animated one whose address serves its first frame. A link to another
 * site may be animated as well; only the browser knows.
 */
type Source =
  | { kind: "uploaded"; still: string; animated: string | null }
  | { kind: "link"; src: string };

/** What is on screen: an `<img>`, the first frame drawn into a `<canvas>`
 * (a link while it does not play), or the initials. */
type Picture =
  | { kind: "image"; src: string }
  | { kind: "first-frame"; src: string }
  | { kind: "initials" };

function sourceOf(url: string): Source {
  return isStoredAvatar(url)
    ? { kind: "uploaded", still: url, animated: animatedAvatarUrl(url) }
    : { kind: "link", src: url };
}

/** An address that failed to load or draw is not tried again: the still
 * stands in for a failed animation, the initials for a failed still. */
function pictureOf(
  url: string | null,
  playing: boolean,
  failed: ReadonlySet<string>,
): Picture {
  if (!url) return { kind: "initials" };
  const source = sourceOf(url);
  if (source.kind === "link") {
    if (failed.has(source.src)) return { kind: "initials" };
    return { kind: playing ? "image" : "first-frame", src: source.src };
  }
  if (playing && source.animated && !failed.has(source.animated))
    return { kind: "image", src: source.animated };
  if (failed.has(source.still)) return { kind: "initials" };
  return { kind: "image", src: source.still };
}

/** Image when there is a working URL, initials otherwise — never a broken image icon.
 *  Initials sit on one of the theme's tile tints, picked by the account id,
 *  so a person keeps one colour on every screen and through renames; where
 *  only a name is known, the name picks it. An animated picture shows its
 *  first frame until it plays; the animation loads only then. */
export function Avatar({
  id,
  name,
  url,
  size = "sm",
  className = "",
  decorative = false,
  title,
  animate = "hover",
  lazy = false,
}: AvatarProps) {
  const t = useT(shell);
  const reducedMotion = useReducedMotion();
  const [hovered, setHovered] = useState(false);
  const [failed, setFailed] = useState<ReadonlySet<string>>(() => new Set());
  const playing = !reducedMotion && (animate === "always" || hovered);
  const picture = pictureOf(url, playing, failed);
  const fail = (src: string) =>
    setFailed((current) => new Set(current).add(src));
  const alt = decorative ? "" : t("avatar.alt", { name });

  return (
    <span
      className={`gel-avatar gel-avatar-${size} ${className}`}
      title={title}
      style={
        picture.kind === "initials"
          ? ({ "--avatar-tint": personTint(id ?? name) } as CSSProperties)
          : undefined
      }
      aria-hidden={
        picture.kind !== "initials" && !decorative ? undefined : true
      }
      // A touch has no hover: there, only the open profile plays.
      onPointerEnter={(event) =>
        setHovered(event.pointerType === "mouse" || event.pointerType === "pen")
      }
      onPointerLeave={() => setHovered(false)}
    >
      {picture.kind === "image" ? (
        <img
          src={picture.src}
          alt={alt}
          loading={lazy ? "lazy" : undefined}
          // Avatar URLs may point anywhere (#208); do not tell that host
          // which Gelabber page the viewer is on.
          referrerPolicy="no-referrer"
          onError={() => fail(picture.src)}
        />
      ) : picture.kind === "first-frame" ? (
        <FirstFrame
          src={picture.src}
          alt={alt}
          onFail={() => fail(picture.src)}
        />
      ) : (
        initials(name)
      )}
    </span>
  );
}

/**
 * The first frame of a picture: drawing an `<img>` into a canvas uses the
 * first frame of an animation (HTML, "drawImage"). A picture of another site
 * taints the canvas, which only stops reading its pixels back.
 */
function FirstFrame({
  src,
  alt,
  onFail,
}: {
  src: string;
  alt: string;
  onFail: () => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const failed = useRef(onFail);
  useEffect(() => {
    failed.current = onFail;
  });
  useEffect(() => {
    const image = new Image();
    image.referrerPolicy = "no-referrer";
    image.onload = () => {
      if (!canvas.current || !drawCovering(canvas.current, image))
        failed.current();
    };
    image.onerror = () => failed.current();
    image.src = src;
    return () => {
      image.onload = null;
      image.onerror = null;
    };
  }, [src]);
  return (
    <canvas
      ref={canvas}
      role={alt ? "img" : undefined}
      aria-label={alt || undefined}
    />
  );
}

/** Fills the canvas with the middle square of `image`, as `object-fit:
 * cover` does, at the canvas's size on screen; false when nothing could be
 * drawn. */
function drawCovering(canvas: HTMLCanvasElement, image: HTMLImageElement) {
  const { naturalWidth: width, naturalHeight: height } = image;
  const context = canvas.getContext("2d");
  if (!context || width === 0 || height === 0) return false;
  const shown = canvas.getBoundingClientRect().width * devicePixelRatio;
  const side = Math.round(Math.min(shown, FRAME_MAX)) || FRAME_MAX;
  const square = Math.min(width, height);
  canvas.width = side;
  canvas.height = side;
  try {
    context.drawImage(
      image,
      (width - square) / 2,
      (height - square) / 2,
      square,
      square,
      0,
      0,
      side,
      side,
    );
  } catch {
    return false;
  }
  return true;
}
