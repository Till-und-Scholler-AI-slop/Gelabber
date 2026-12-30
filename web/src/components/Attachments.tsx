// Attachments of a message: pictures in a mosaic, video and audio in the
// browser's own player, text as its first lines, every other file as a
// download (issue #255).

import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type RefObject,
  type SyntheticEvent,
} from "react";

import {
  attachmentDownloadUrl,
  attachmentUrl,
  thumbnailUrl,
} from "../messages/api.ts";
import { CodeText } from "../messages/CodeText.tsx";
import { codeTokens } from "../messages/codeTokens.ts";
import { useAutoplay } from "../messages/displaySettings.ts";
import { useAwaitsThumbnail } from "../messages/freshPictures.ts";
import { localCopy, releaseCopy } from "../messages/pending.ts";
import { useAttachmentText, useEditAltText } from "../messages/queries.ts";
import { isPendingId } from "../servers/pendingId.ts";
import { takeStamp } from "../auth/scope.ts";
import {
  formatSize,
  isAudioType,
  isImageType,
  isVideoType,
} from "../messages/rules.ts";
import {
  EXPANDED_LINES,
  fileLanguage,
  hasTextPreview,
  PREVIEW_LINES,
  previewText,
} from "../messages/textPreview.ts";
import type { Attachment } from "../messages/types.ts";
import { attachmentLabel } from "../messages/voiceMessage.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { namedLikeTheme } from "../theme/themeFile.ts";
import { AltTextDialog } from "./AltTextDialog.tsx";
import { AttachmentTheme } from "./AttachmentTheme.tsx";
import { notifyError } from "./toasts.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatNumber } from "../i18n/format.ts";
import { useDownload } from "./download.ts";
import { playable, useCovers, type Covers } from "./fileFace.ts";
import { CheckIcon, PaperclipIcon, PauseIcon, PlayIcon } from "./Icons.tsx";
import {
  imageFit,
  knownImageSize,
  mosaic,
  PICTURE_BOX,
  placeholderColour,
  rememberImageSize,
} from "./imageBox.ts";
import { KeepPlace } from "./keepPlace.ts";
import { lightboxImage } from "./lightboxImage.ts";
import { reloadMedia } from "./mediaReload.ts";
import { OpenViewer } from "./openViewer.ts";
import { isPlainClick } from "./plainClick.ts";
import {
  isPlaybackSpeed,
  playAt,
  PLAYBACK_SPEEDS,
  setPlaybackSpeed,
  usePlaybackSpeed,
} from "./playbackSpeed.ts";
import { RowMenu } from "./RowMenu.tsx";
import { SpoilerCover } from "./SpoilerCover.tsx";
import { usePlayback } from "./usePlayback.ts";
import { VoiceMessage } from "./VoiceMessage.tsx";
import { useSeen } from "../lib/useSeen.ts";

/** Where my own message's alt texts are changed (#575). */
export type AltTextTarget = { messageId: string; channelId: string };

export function AttachmentList({
  attachments,
  editAlt,
}: {
  attachments: Attachment[];
  /** Set on my own sent message: its pictures' alt texts can be edited. */
  editAlt?: AltTextTarget;
}) {
  const [editing, setEditing] = useState<Attachment | null>(null);
  const covers = useCovers();
  if (attachments.length === 0) return null;
  const images = attachments.filter((a) => isImageType(a.content_type));
  const others = attachments.filter((a) => !isImageType(a.content_type));
  return (
    <div className="lr-attachments">
      {images.length > 0 ? (
        <Pictures
          pictures={images}
          {...covers}
          onEditAlt={editAlt ? setEditing : undefined}
        />
      ) : null}
      {editAlt && editing ? (
        <AltTextEditor
          key={editing.id}
          target={editAlt}
          attachment={editing}
          onClose={() => setEditing(null)}
        />
      ) : null}
      <OtherFiles files={others} {...covers} />
    </div>
  );
}

/** One file as large as its place allows, such as a media post's (GEL-276).
 *  A picture opens the viewer, which steps through the pictures `among` the
 *  files. */
export function LargeAttachment({
  attachment,
  among,
  editAlt,
  ...covers
}: Covers & {
  attachment: Attachment;
  among: Attachment[];
  editAlt?: AltTextTarget;
}) {
  const [editing, setEditing] = useState<Attachment | null>(null);
  if (!isImageType(attachment.content_type))
    return <OtherFiles files={[attachment]} {...covers} />;
  return (
    <>
      <AttachmentImage
        attachment={attachment}
        gallery={among.filter(
          (file) => isImageType(file.content_type) && !covers.isCovered(file),
        )}
        large
        onReveal={
          covers.isCovered(attachment)
            ? () => covers.onReveal([attachment])
            : undefined
        }
        onEditAlt={editAlt ? setEditing : undefined}
      />
      {editAlt && editing ? (
        <AltTextEditor
          target={editAlt}
          attachment={editing}
          onClose={() => setEditing(null)}
        />
      ) : null}
    </>
  );
}

/** The attachments of a search hit: small pictures, and every other file as
 * a row (GEL-141). */
export function SmallAttachments({
  attachments,
}: {
  attachments: Attachment[];
}) {
  const covers = useCovers();
  const images = attachments.filter((a) => isImageType(a.content_type));
  if (attachments.length === 0) return null;
  return (
    <div className="lr-attachments is-small">
      {images.length > 0 ? (
        <Pictures pictures={images} small {...covers} />
      ) : null}
      <OtherFiles
        files={attachments.filter((a) => !isImageType(a.content_type))}
        small
        {...covers}
      />
    </div>
  );
}

/** The files that are no pictures; `small`: each one a row. */
export function OtherFiles({
  files,
  small,
  isCovered,
  onReveal,
}: Covers & { files: Attachment[]; small?: boolean }) {
  const File = small ? AttachmentFile : OtherFile;
  return files.map((attachment) =>
    attachment.spoiler ? (
      <div key={attachment.id} className="lr-spoiler-file" tabIndex={-1}>
        {isCovered(attachment) ? (
          <CoveredFile
            attachment={attachment}
            small={small}
            onReveal={() => onReveal([attachment])}
          />
        ) : (
          <File attachment={attachment} />
        )}
      </div>
    ) : (
      <File key={attachment.id} attachment={attachment} />
    ),
  );
}

/** Any file but a picture. */
function OtherFile({ attachment }: { attachment: Attachment }) {
  const type = attachment.content_type;
  if (attachment.voice) {
    const file = <AttachmentFile attachment={attachment} />;
    return playable("audio", opusIn(type)) ? (
      <VoiceMessage
        attachment={attachment}
        voice={attachment.voice}
        upload={<UploadState attachment={attachment} />}
        unplayable={file}
      />
    ) : (
      file
    );
  }
  if (isVideoType(type) || isAudioType(type))
    return <AttachmentMedia attachment={attachment} />;
  if (
    hasTextPreview(attachment) &&
    // Still uploading: nothing to read yet.
    !isPendingId(attachment.id)
  ) {
    const text = <AttachmentText attachment={attachment} />;
    return namedLikeTheme(attachment) ? (
      <AttachmentTheme
        attachmentId={attachment.id}
        file={text}
        download={
          <DownloadLink
            href={attachmentDownloadUrl(attachment.id)}
            filename={attachment.filename}
          />
        }
      />
    ) : (
      text
    );
  }
  return <AttachmentFile attachment={attachment} />;
}

/** How near the screen a video loads its first picture (GEL-1023). Those
 *  further away would take the connection from the ones on it. */
const VIDEO_MARGIN = 300;

/** A video's `preload`: nothing until it was near the screen. */
function useVideoPreload(video: RefObject<HTMLVideoElement | null>) {
  return useSeen(video, VIDEO_MARGIN) ? "metadata" : "none";
}

/** A covered video's blurred first picture. */
function CoveredVideo({ src }: { src: string }) {
  const video = useRef<HTMLVideoElement>(null);
  return (
    <video
      ref={video}
      src={src}
      preload={useVideoPreload(video)}
      playsInline
      muted
    />
  );
}

/** A spoiler not yet revealed (GEL-112): a video's blurred first picture, any
 *  other file a row without its name. */
function CoveredFile({
  attachment,
  small,
  onReveal,
}: {
  attachment: Attachment;
  small?: boolean;
  onReveal: () => void;
}) {
  const type = attachment.content_type;
  if (
    !small &&
    isVideoType(type) &&
    playable("video", type) &&
    !isPendingId(attachment.id)
  )
    return (
      <SpoilerCover className="lr-attachment-media" onReveal={onReveal}>
        <CoveredVideo src={attachmentUrl(attachment.id)} />
      </SpoilerCover>
    );
  return (
    <SpoilerCover onReveal={onReveal}>
      <PaperclipIcon size={15} />
      <UploadState attachment={attachment} />
    </SpoilerCover>
  );
}

/** One picture in its own shape, or several as a mosaic by count (#574):
 *  1 / 2 halves / 1 big and 2 / 2×2 / 2 and 3 / 3×2, the last tile "+N"
 *  past six. Every box is known before a byte loads (imageBox.ts). */
function Pictures({
  pictures,
  small,
  isCovered,
  onReveal,
  onEditAlt,
}: Covers & {
  pictures: Attachment[];
  small?: boolean;
  onEditAlt?: (attachment: Attachment) => void;
}) {
  const t = useT(chat);
  const gallery = pictures.filter((picture) => !isCovered(picture));
  if (pictures.length === 1)
    return (
      <AttachmentImage
        attachment={pictures[0]!}
        gallery={gallery}
        small={small}
        onReveal={
          isCovered(pictures[0]!) ? () => onReveal(pictures) : undefined
        }
        onEditAlt={onEditAlt}
      />
    );
  const layout = mosaic(pictures.length);
  const shown = pictures.slice(0, layout.tiles);
  const hidden = pictures.length - shown.length;
  return (
    <div className={`lr-attachment-grid ${layout.name}`}>
      {shown.map((attachment, index) => {
        // The last tile also stands for the pictures past it, which only
        // the viewer shows.
        const covered = (
          index === shown.length - 1 ? pictures.slice(index) : [attachment]
        ).filter(isCovered);
        return (
          <AttachmentImage
            key={attachment.id}
            attachment={attachment}
            gallery={gallery}
            onReveal={covered.length > 0 ? () => onReveal(covered) : undefined}
            tile
            onEditAlt={onEditAlt}
            more={
              index === shown.length - 1 && hidden > 0
                ? t("attachment.more", { count: String(hidden) })
                : undefined
            }
            moreCount={index === shown.length - 1 ? hidden : 0}
          />
        );
      })}
    </div>
  );
}

/** "Herunterladen", which says so once the download started (#391). */
export function DownloadLink({
  href,
  filename,
  className,
}: {
  href: string;
  filename: string;
  className?: string;
}) {
  const t = useT(chat);
  const { started, link } = useDownload();
  return (
    <a href={href} download={filename} className={className} {...link}>
      {started ? (
        <span role="status">{t("attachment.downloadStarted")}</span>
      ) : (
        t("attachment.download")
      )}
    </a>
  );
}

function UploadState({ attachment }: { attachment: Attachment }) {
  const t = useT(chat);
  if (!attachment.upload || attachment.upload === "done") return null;
  if (attachment.upload === "uploading" && attachment.progress !== undefined) {
    const percent = Math.round(attachment.progress * 100);
    return (
      <span className="lr-attachment-upload has-progress" role="status">
        {t("attachment.uploadProgress", { percent: String(percent) })}
        <span
          className="lr-attachment-progress"
          aria-hidden="true"
          style={{ width: `${percent}%` }}
        />
      </span>
    );
  }
  return (
    <span className="lr-attachment-upload" role="status">
      {t(
        attachment.upload === "uploading"
          ? "attachment.uploading"
          : "attachment.waiting",
      )}
    </span>
  );
}

/** The box of a search hit's picture. */
const SMALL_BOX = 160;

/** Animated pictures up to this size play inline; larger ones show their
 *  first frame and play in the viewer (#574). */
const ANIMATED_INLINE_MAX = 5 * 1024 * 1024;

/** One picture: alone in its own box, or a `tile` of a mosaic. */
function AttachmentImage({
  attachment,
  gallery,
  tile = false,
  small = false,
  large = false,
  more,
  moreCount = 0,
  onReveal,
  onEditAlt,
}: {
  attachment: Attachment;
  gallery: Attachment[];
  /** Set while the picture is covered (GEL-112): a click reveals it. */
  onReveal?: () => void;
  tile?: boolean;
  /** No side longer than SMALL_BOX. */
  small?: boolean;
  /** Up to its own size, and as high as `--lr-large-height` (chat.css). */
  large?: boolean;
  /** "+N" over the last tile, for the pictures the mosaic leaves out. */
  more?: string;
  moreCount?: number;
  onEditAlt?: (attachment: Attachment) => void;
}) {
  const t = useT(chat);
  const openViewer = useContext(OpenViewer);
  const [failed, setFailed] = useState(false);
  // A new key mounts a new <img>, which asks the API again. The first
  // failure retries by itself; the second shows the error card.
  const [attempt, setAttempt] = useState(0);
  const [natural, setNatural] = useState(() => knownImageSize(attachment));
  const size = knownImageSize(attachment) ?? natural;
  const whole = !tile && size ? imageFit(size) : undefined;
  const shrink =
    small && whole
      ? Math.min(1, SMALL_BOX / Math.max(whole.width, whole.height))
      : 1;
  const fit = whole && {
    width: whole.width * shrink,
    height: whole.height * shrink,
  };
  // Size known: the picture's own box, reserved before it arrives, so
  // loading does not move the list.
  const sized =
    large && size
      ? {
          width: `min(100%, ${size.width}px, var(--lr-large-height) * ${size.width / size.height})`,
          aspectRatio: `${size.width} / ${size.height}`,
        }
      : fit
        ? {
            width: `min(100%, ${fit.width}px)`,
            aspectRatio: `${fit.width} / ${fit.height}`,
          }
        : undefined;
  const colour = placeholderColour(attachment);
  const original = attachment.preview_url ?? attachmentUrl(attachment.id);
  const playsInline =
    attachment.animated === true && attachment.size <= ANIMATED_INLINE_MAX;
  const autoplay = useAutoplay();
  const { playing, toggle, watch } = usePlayback(autoplay);
  // An animation that does not start on its own has a play button, but not
  // under a spoiler's cover or a "+N".
  const startable = playsInline && !autoplay && !onReveal && moreCount === 0;
  const atRest = playsInline && !(startable ? playing : autoplay);
  // Its still is the thumbnail. Only the server makes one: until it has,
  // there is nothing to show that does not move.
  const withoutStill = atRest && attachment.thumbnail !== true;
  const thumbed =
    attachment.thumbnail === true &&
    (atRest || (!attachment.preview_url && !playsInline));
  const copy = localCopy(attachment.id);
  const awaited = useAwaitsThumbnail(attachment) && !copy;
  const src = thumbed ? thumbnailUrl(attachment.id, 400) : (copy ?? original);
  // The thumbnails are measured on the long edge, so each one's width
  // is the picture's share of it; and boxes are drawn with cover, so the
  // width the picture is drawn at is the box's, or more for a picture
  // wider than its box (cropped, or a tile, taken as square).
  const ratio = size ? size.width / size.height : 1;
  const thumbWidth = (edge: number) =>
    Math.max(1, Math.round(edge * Math.min(1, ratio)));
  const srcSet = thumbed
    ? `${thumbnailUrl(attachment.id, 400)} ${thumbWidth(400)}w, ${thumbnailUrl(attachment.id, 800)} ${thumbWidth(800)}w`
    : undefined;
  const wide = Math.max(1, ratio);
  const sizes = thumbed
    ? large
      ? `min(100vw, ${size?.width ?? 800}px)`
      : tile
        ? `(max-width: 600px) ${Math.ceil(50 * wide)}vw, ${Math.ceil(200 * wide)}px`
        : `${Math.ceil(fit ? Math.max(fit.width, fit.height * ratio) : PICTURE_BOX)}px`
    : undefined;
  if (failed && !onReveal)
    return (
      <AttachmentImageFailed
        attachment={attachment}
        style={sized}
        onRetry={() => {
          setFailed(false);
          setAttempt((n) => n + 1);
        }}
      />
    );
  const className = [
    "lr-attachment-image",
    sized ? "is-sized" : "",
    tile ? "is-tile" : "",
    large ? "is-large" : "",
    !size && !tile ? "is-unsized" : "",
  ]
    .filter(Boolean)
    .join(" ");
  const box = {
    ...sized,
    ...(colour ? { backgroundColor: colour } : {}),
  };
  const picture =
    withoutStill || awaited ? null : (
      <img
        key={attempt}
        src={src}
        srcSet={srcSet}
        sizes={sizes}
        alt={onReveal ? "" : (attachment.description ?? attachment.filename)}
        decoding="async"
        loading="lazy"
        onLoad={(event) => {
          if (thumbed) releaseCopy(attachment.id);
          if (knownImageSize(attachment)) return;
          const { naturalWidth: width, naturalHeight: height } =
            event.currentTarget;
          if (width <= 0 || height <= 0) return;
          rememberImageSize(attachment, { width, height });
          setNatural((known) =>
            known?.width === width && known.height === height
              ? known
              : { width, height },
          );
        }}
        // A picture that cannot load (storage unreachable, link expired,
        // file gone) says so instead of leaving an empty box (#348), after
        // one more try of its own.
        onError={() => {
          if (attempt === 0) setAttempt(1);
          else setFailed(true);
        }}
      />
    );
  const overlays = (
    <>
      {more && moreCount > 0 ? (
        <span className="lr-attachment-more" aria-hidden="true">
          +{moreCount}
        </span>
      ) : null}
      <UploadState attachment={attachment} />
    </>
  );
  if (onReveal)
    return (
      <div className={tile ? "lr-picture is-tile" : "lr-picture"} tabIndex={-1}>
        <SpoilerCover className={className} style={box} onReveal={onReveal}>
          {failed ? null : picture}
          {overlays}
        </SpoilerCover>
      </div>
    );
  return (
    <div
      className={tile ? "lr-picture is-tile" : "lr-picture"}
      // Else as wide as what the box holds: nothing yet, or a thumbnail
      // smaller than the picture.
      style={sized && { width: sized.width }}
      data-picture={attachment.id}
      tabIndex={attachment.spoiler ? -1 : undefined}
      {...(startable ? watch : {})}
    >
      <a
        href={original}
        // The link stays for "open in new tab"; a click shows the
        // picture here, also where no new tab exists (desktop app,
        // installed web app).
        onClick={(event) => {
          if (!isPlainClick(event)) return;
          event.preventDefault();
          if (isPendingId(attachment.id)) return;
          openViewer({
            image: lightboxImage(attachment),
            gallery: gallery
              .filter((picture) => !isPendingId(picture.id))
              .map(lightboxImage),
          });
        }}
        // The "+N" over the last tile is part of the link's name, as a
        // label on the span inside is not read.
        aria-label={[
          t("attachment.enlargeLabel", {
            name: attachment.description ?? attachment.filename,
          }),
          more && moreCount > 0 ? more : "",
        ]
          .filter(Boolean)
          .join(", ")}
        className={className}
        style={box}
      >
        {picture}
        {attachment.animated && !playsInline ? (
          <span className="lr-attachment-badge">
            {t("attachment.animated")}
          </span>
        ) : null}
        {overlays}
      </a>
      {startable ? (
        <button
          type="button"
          className="lr-attachment-play"
          // A neutral name: the pressed state already says whether it plays.
          aria-label={t("gif.animationLabel", {
            label: attachment.description ?? attachment.filename,
          })}
          aria-pressed={playing}
          onClick={toggle}
        >
          {playing ? <PauseIcon size={12} /> : <PlayIcon size={12} />}
          {t("attachment.animated")}
        </button>
      ) : null}
      <AltTextBadge
        attachment={attachment}
        onEdit={
          onEditAlt && !isPendingId(attachment.id)
            ? () => onEditAlt(attachment)
            : undefined
        }
      />
    </div>
  );
}

/** "ALT" on a picture with an alt text: a hover with the mouse or a tap
 *  shows it (#575). On my own pictures it also offers to add or change
 *  it. The text itself reaches screen readers as the picture's `alt`. */
function AltTextBadge({
  attachment,
  onEdit,
}: {
  attachment: Attachment;
  onEdit?: () => void;
}) {
  const t = useT(chat);
  const [open, setOpen] = useState(false);
  const hovered = useRef(false);
  const badge = useRef<HTMLButtonElement>(null);
  const bubble = useRef<HTMLSpanElement>(null);
  // A mouse leaving for the bubble crosses a small gap: closing waits.
  const closing = useRef<number | undefined>(undefined);
  // Where the bubble goes: fixed to the badge, outside the mosaic's clip.
  const [at, setAt] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    maxHeight: number;
  }>();
  const text = attachment.description;
  const show = (next: boolean) => {
    const box = badge.current?.getBoundingClientRect();
    if (next && box) {
      // Below the badge, or above it where more room is (a picture low
      // in the window); never past the window's edge.
      const below = window.innerHeight - box.bottom - 12;
      const above = box.top - 12;
      const left = Math.max(8, Math.min(box.left, window.innerWidth - 328));
      const cap = Math.min(320, window.innerHeight * 0.4);
      setAt(
        below >= 160 || below >= above
          ? { top: box.bottom + 4, left, maxHeight: Math.min(below, cap) }
          : {
              bottom: window.innerHeight - box.top + 4,
              left,
              maxHeight: Math.min(above, cap),
            },
      );
    }
    setOpen(next);
  };
  useEffect(() => () => window.clearTimeout(closing.current), []);
  // The list scrolls under a fixed bubble: it goes. Scrolling the bubble
  // itself (a long text) keeps it.
  useEffect(() => {
    if (!open) return;
    const hide = (event: Event) => {
      if (
        event.target instanceof Node &&
        bubble.current?.contains(event.target)
      )
        return;
      setOpen(false);
    };
    window.addEventListener("scroll", hide, { capture: true, passive: true });
    window.addEventListener("resize", hide);
    return () => {
      window.removeEventListener("scroll", hide, { capture: true });
      window.removeEventListener("resize", hide);
    };
  }, [open]);
  if (!text && !onEdit) return null;
  if (!text)
    return (
      <button
        type="button"
        className="lr-alt-badge is-empty"
        onClick={onEdit}
        aria-label={`${t("altText.add")}: ${attachment.filename}`}
        title={t("altText.add")}
      >
        {t("altText.badge")}
      </button>
    );
  return (
    <span
      className="lr-alt"
      onPointerEnter={() => window.clearTimeout(closing.current)}
      onPointerLeave={(event) => {
        if (event.pointerType !== "mouse") return;
        window.clearTimeout(closing.current);
        closing.current = window.setTimeout(() => {
          hovered.current = false;
          show(false);
        }, 200);
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open) {
          event.stopPropagation();
          show(false);
        }
      }}
    >
      {/* No expanded state for screen readers: the text it shows is
          already the picture's name, and is hidden from them here. */}
      <button
        ref={badge}
        type="button"
        className="lr-alt-badge"
        aria-label={t("altText.show")}
        onPointerEnter={(event) => {
          if (event.pointerType !== "mouse") return;
          hovered.current = true;
          show(true);
        }}
        // A mouse opened it on hover already: its click keeps it open.
        onClick={() => show(hovered.current ? true : !open)}
      >
        {t("altText.badge")}
      </button>
      {open ? (
        <span ref={bubble} className="lr-alt-text" style={at}>
          {/* First, so a long text does not push it out of reach. */}
          {onEdit ? (
            <button type="button" onClick={onEdit}>
              {t("altText.edit")}
            </button>
          ) : null}
          {/* Already read out as the picture's alt. */}
          <span aria-hidden="true">{text}</span>
        </span>
      ) : null}
    </span>
  );
}

/** The alt text dialog for one of my sent pictures; saved as an edit. */
function AltTextEditor({
  target,
  attachment,
  onClose,
}: {
  target: AltTextTarget;
  attachment: Attachment;
  onClose: () => void;
}) {
  const edit = useEditAltText(target.channelId);
  return (
    <AltTextDialog
      name={attachment.filename}
      preview={
        attachment.thumbnail
          ? thumbnailUrl(attachment.id, 400)
          : attachmentUrl(attachment.id)
      }
      initial={attachment.description ?? ""}
      pending={edit.isPending}
      onClose={onClose}
      onSave={(text) => {
        const scope = takeStamp();
        if (!scope) return;
        edit.mutate(
          {
            messageId: target.messageId,
            attachmentId: attachment.id,
            text,
            scope,
          },
          {
            onSuccess: onClose,
            onError: (error) =>
              notifyError(error, translate(chat, "altText.saveFailed")),
          },
        );
      }}
    />
  );
}

/** The box of a picture that did not load: what failed, a retry, and the
 *  file itself, which may still arrive as a download. Same height as a
 *  picture still loading, so the list does not move. */
export function AttachmentImageFailed({
  attachment,
  onRetry,
  style,
}: {
  attachment: Attachment;
  onRetry: () => void;
  /** The box of the picture it replaces. */
  style?: CSSProperties;
}) {
  const t = useT(chat);
  return (
    <div className="lr-attachment-image is-failed" role="group" style={style}>
      <p className="lr-attachment-image-error">
        <PaperclipIcon size={15} />
        <span className="lr-attachment-image-name">{attachment.filename}</span>
        <span role="status">{t("attachment.imageFailed")}</span>
        <span className="lr-attachment-image-actions">
          <button type="button" onClick={onRetry}>
            {t("attachment.reload")}
          </button>
          {isPendingId(attachment.id) ? null : (
            <DownloadLink
              href={attachmentDownloadUrl(attachment.id)}
              filename={attachment.filename}
            />
          )}
        </span>
      </p>
    </div>
  );
}

/** The type with the codec a voice message has in it: Opus, but in the MP4 of
 *  Safari (`TYPES` in messages/voiceRecorder.ts). */
function opusIn(type: string): string {
  return type === "audio/mp4" ? type : `${type}; codecs=opus`;
}

function AttachmentMedia({ attachment }: { attachment: Attachment }) {
  const t = useT(chat);
  const kind = isVideoType(attachment.content_type) ? "video" : "audio";
  const [failed, setFailed] = useState(
    () => !playable(kind, attachment.content_type),
  );
  const lastReload = useRef(-Infinity);
  const video = useRef<HTMLVideoElement>(null);
  const preload = useVideoPreload(video);
  const download = useDownload();
  const onError = (event: SyntheticEvent<HTMLMediaElement>) => {
    const now = Date.now();
    if (reloadMedia(event.currentTarget, lastReload.current, now))
      lastReload.current = now;
    else setFailed(true);
  };
  // Still uploading: nothing to stream yet.
  if (failed || isPendingId(attachment.id))
    return <AttachmentFile attachment={attachment} />;
  const src = attachmentUrl(attachment.id);
  return (
    <figure className={`lr-attachment-media is-${kind}`}>
      {kind === "video" ? (
        <video
          ref={video}
          src={src}
          controls
          preload={preload}
          playsInline
          onError={onError}
          aria-label={attachment.filename}
        />
      ) : (
        <audio
          src={src}
          controls
          preload="metadata"
          onError={onError}
          aria-label={attachment.filename}
        />
      )}
      <figcaption>
        <a
          href={attachmentDownloadUrl(attachment.id)}
          download={attachment.filename}
          {...download.link}
        >
          {attachment.filename}
        </a>
        {download.started ? (
          <span role="status">{t("attachment.downloadStarted")}</span>
        ) : (
          <span>{formatSize(attachment.size)}</span>
        )}
        {kind === "video" ? <SpeedButton video={video} /> : null}
      </figcaption>
    </figure>
  );
}

/** How fast the video plays, and the menu to change it for all of them
 *  (GEL-128). */
function SpeedButton({ video }: { video: RefObject<HTMLVideoElement | null> }) {
  const t = useT(chat);
  const speed = usePlaybackSpeed();
  // This video's own: the browser's menu also offers speeds ours does not.
  const [rate, setRate] = useState<number>(speed);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const player = video.current;
    if (!player) return;
    const onRateChange = () => {
      setRate(player.playbackRate);
      if (isPlaybackSpeed(player.playbackRate))
        setPlaybackSpeed(player.playbackRate);
    };
    player.addEventListener("ratechange", onRateChange);
    playAt(player, speed);
    return () => player.removeEventListener("ratechange", onRateChange);
  }, [video, speed]);
  const times = (value: number) => `${formatNumber(value)}×`;
  return (
    <>
      <button
        ref={button}
        type="button"
        className="lr-attachment-speed"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${t("attachment.speed")}: ${times(rate)}`}
        title={t("attachment.speed")}
        onClick={() => setOpen(!open)}
      >
        {times(rate)}
      </button>
      <RowMenu
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={t("attachment.speed")}
        entries={PLAYBACK_SPEEDS.map((value) => ({
          kind: "radio",
          label: times(value),
          checked: value === rate,
          onSelect: () => {
            setPlaybackSpeed(value);
            // Also where the choice is the same and only this video differs.
            if (video.current) playAt(video.current, value);
          },
        }))}
      />
    </>
  );
}

/** A text file's first lines, more of them in place, and the way to all of
 *  them (GEL-128). */
function AttachmentText({ attachment }: { attachment: Attachment }) {
  const t = useT(chat);
  const openViewer = useContext(OpenViewer);
  const card = useRef<HTMLDivElement>(null);
  const { data: text, isError } = useAttachmentText(
    attachment.id,
    useSeen(card),
  );
  const keepPlace = useContext(KeepPlace);
  const [expanded, setExpanded] = useState(false);
  const preview = useMemo(() => {
    if (text === undefined) return null;
    const { shown, more } = previewText(
      text,
      expanded ? EXPANDED_LINES : PREVIEW_LINES,
    );
    return {
      tokens: codeTokens(fileLanguage(attachment.filename), shown),
      more,
    };
  }, [text, expanded, attachment.filename]);
  const download = (
    <DownloadLink
      href={attachmentDownloadUrl(attachment.id)}
      filename={attachment.filename}
    />
  );
  const fold = t(expanded ? "attachment.collapse" : "attachment.expand");
  return (
    <div ref={card} className="lr-attachment-text">
      <div className="lr-attachment-text-head">
        <PaperclipIcon size={15} />
        <span title={attachment.filename}>{attachment.filename}</span>
        <span>{formatSize(attachment.size)}</span>
      </div>
      {isError ? (
        <p className="lr-attachment-text-state">
          {t("attachment.previewFailed")} {download}
        </p>
      ) : (
        <>
          {preview ? (
            <pre>
              <code>
                <CodeText tokens={preview.tokens} />
              </code>
            </pre>
          ) : (
            <p className="lr-attachment-text-state is-loading">
              {t("attachment.previewLoading")}
            </p>
          )}
          <div className="lr-attachment-text-actions">
            {preview && (expanded || preview.more > 0) ? (
              <button
                type="button"
                aria-label={`${fold}: ${attachment.filename}`}
                onClick={(event) => {
                  keepPlace(event.currentTarget, !expanded);
                  setExpanded(!expanded);
                }}
              >
                {fold}
              </button>
            ) : null}
            {text !== undefined ? (
              <button
                type="button"
                aria-label={`${t("attachment.open")}: ${attachment.filename}`}
                onClick={() => openViewer({ file: { attachment, text } })}
              >
                {t("attachment.open")}
              </button>
            ) : null}
            {download}
            {preview && preview.more > 0 ? (
              <span>{t("attachment.moreLines", { count: preview.more })}</span>
            ) : null}
          </div>
        </>
      )}
    </div>
  );
}

function AttachmentFile({ attachment }: { attachment: Attachment }) {
  const t = useT(chat);
  const { started, link } = useDownload();
  return (
    <a
      // Saved, never opened: an installed app has no back button to
      // return from a file, and after MinIO's redirect the browser
      // ignores `download` and would leave the app (and a call).
      href={attachmentDownloadUrl(attachment.id)}
      download={attachment.filename}
      className="lr-attachment-file"
      {...link}
    >
      {started ? <CheckIcon size={15} /> : <PaperclipIcon size={15} />}
      <span>{attachmentLabel(attachment)}</span>
      {started ? (
        <span role="status">{t("attachment.downloadStarted")}</span>
      ) : (
        <span>{formatSize(attachment.size)}</span>
      )}
      <UploadState attachment={attachment} />
    </a>
  );
}
