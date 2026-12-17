import { useCallback, useContext, useEffect, useRef, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { removePreviews } from "../messages/api.ts";
import { confirmLeaving } from "../messages/externalLinks.tsx";
import { linkFileName } from "../messages/previews.ts";
import { asPreviewList, type LinkPreview } from "../messages/types.ts";
import { CloseIcon } from "./Icons.tsx";
import { imageFit } from "./imageBox.ts";
import { OpenImage } from "./openImage.ts";
import { notifyError } from "./toasts.ts";

/** Below this width the image is a thumbnail beside the text; on phones
 *  every image is (chat.css). */
const LARGE_IMAGE_MIN_WIDTH = 400;

/**
 * Link preview cards under a message (#254). Everything here comes from
 * the API: images from `/api/previews/…`, so the browser contacts no
 * linked site. A YouTube video loads from `youtube-nocookie.com` only once
 * the viewer presses play, and so does a direct video or audio link from
 * its own host (GEL-159); its card says so before the click.
 */
export function LinkPreviews({
  messageId,
  previews,
  canRemove,
}: {
  messageId: string;
  previews: unknown;
  canRemove: boolean;
}) {
  const list = asPreviewList(previews);
  if (list.length === 0) return null;
  return (
    <div className="lr-previews">
      {list.map((preview) => (
        <PreviewCard
          key={preview.url}
          preview={preview}
          onRemove={
            canRemove
              ? () => {
                  removePreviews(messageId).catch(notifyError);
                }
              : null
          }
        />
      ))}
    </div>
  );
}

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

type CardProps = { preview: LinkPreview; onRemove: (() => void) | null };

function PreviewCard({ preview, onRemove }: CardProps) {
  if (preview.kind === "image")
    return <PreviewPicture preview={preview} onRemove={onRemove} />;
  if (preview.kind === "video" || preview.kind === "audio")
    return <PreviewMedia preview={preview} onRemove={onRemove} />;
  return <PageCard preview={preview} onRemove={onRemove} />;
}

function RemoveButton({ onRemove }: { onRemove: (() => void) | null }) {
  const t = useT(chat);
  if (!onRemove) return null;
  return (
    <button
      type="button"
      className="lr-preview-remove"
      title={t("preview.remove")}
      aria-label={t("preview.remove")}
      onClick={onRemove}
    >
      <CloseIcon size={12} />
    </button>
  );
}

/** The longer edge of a paused picture's still, in canvas pixels. */
const STILL_MAX_EDGE = 800;

/**
 * A direct picture link (GEL-159): the stored picture alone, in the box of
 * a single attachment. A still picture opens large; an animated one is a
 * play/pause toggle like a GIF message (WCAG 2.2.2), on its first frame
 * while motion is reduced, unless hovered or chosen. The first frame is
 * drawn from the loaded picture onto a canvas, so the server keeps no still.
 */
export function PreviewPicture({ preview, onRemove }: CardProps) {
  const t = useT(chat);
  const openImage = useContext(OpenImage);
  const reduced = useReducedMotion();
  // The stored picture can be gone: the address then stands in its place,
  // since the message text no longer shows it.
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<boolean | null>(null);
  const [hover, setHover] = useState(false);
  const picture = useRef<HTMLImageElement>(null);
  const still = useRef<HTMLCanvasElement>(null);
  const image = preview.image;
  const animated = image?.animated === true;
  const playing = chosen ?? (!reduced || hover);
  const paused = animated && !playing;
  const drawStill = useCallback(() => {
    const img = picture.current;
    const canvas = still.current;
    if (!img || !canvas || !img.complete || img.naturalWidth === 0) return;
    canvas.getContext("2d")?.drawImage(img, 0, 0, canvas.width, canvas.height);
  }, []);
  // The canvas mounts when the picture pauses, maybe after it loaded.
  useEffect(() => {
    if (paused) drawStill();
  }, [paused, drawStill]);
  if (!image) return null;
  // The still is drawn for the box (at most 400px, twice that on a dense
  // screen), not at the stored size: a 4096px canvas holds 64 MB per picture.
  const stillScale = Math.min(
    1,
    STILL_MAX_EDGE / Math.max(image.width, image.height),
  );
  const name = linkFileName(preview.url) ?? hostOf(preview.url);
  if (failed)
    return (
      <div className="lr-preview-picture is-failed">
        <a
          className="lr-preview-fallback"
          href={preview.url}
          target="_blank"
          rel="noopener noreferrer nofollow"
          onClick={confirmLeaving}
        >
          {preview.url}
        </a>
        <RemoveButton onRemove={onRemove} />
      </div>
    );
  const fit = imageFit(image);
  const control = animated
    ? {
        "aria-label": t("gif.animationLabel", { label: name }),
        "aria-pressed": playing,
        onClick: () => setChosen(!playing),
        onPointerEnter: () => setHover(true),
        onPointerLeave: () => setHover(false),
      }
    : {
        "aria-label": t("preview.enlargeLabel", { name }),
        title: t("preview.enlarge"),
        onClick: () =>
          openImage({
            id: `preview:${preview.url}`,
            src: image.url,
            filename: name,
          }),
      };
  return (
    <div
      className="lr-preview-picture"
      style={{
        width: `min(100%, ${fit.width}px)`,
        aspectRatio: `${fit.width} / ${fit.height}`,
      }}
    >
      <button
        type="button"
        className={`lr-preview-picture-button${animated ? " is-animated" : ""}`}
        {...control}
      >
        {/* Paused, it stays laid out: a lazy picture without a box would
            never load, and its first frame is drawn from it. */}
        <img
          ref={picture}
          src={image.url}
          alt={name}
          className={paused ? "is-paused" : undefined}
          loading="lazy"
          decoding="async"
          onLoad={drawStill}
          onError={() => setFailed(true)}
        />
        {paused ? (
          <>
            <canvas
              ref={still}
              className="lr-preview-still"
              width={Math.max(1, Math.round(image.width * stillScale))}
              height={Math.max(1, Math.round(image.height * stillScale))}
              aria-hidden="true"
            />
            <span className="lr-message-gif-badge" aria-hidden="true">
              GIF{/* i18n-ok */}
            </span>
          </>
        ) : null}
      </button>
      <RemoveButton onRemove={onRemove} />
    </div>
  );
}

/**
 * A direct video or audio link (GEL-159): a card with a play button. No
 * player and no request to the host exist before the click; the card says
 * where the file will load from. A file that cannot play says so and
 * keeps its link.
 */
export function PreviewMedia({ preview, onRemove }: CardProps) {
  const t = useT(chat);
  const [state, setState] = useState<"ready" | "playing" | "failed">("ready");
  const host = hostOf(preview.url);
  const name = preview.title ?? host;
  const video = preview.kind === "video";
  const title = preview.title;
  const label = video
    ? title
      ? t("preview.playTitledLabel", { title })
      : t("preview.playLabel")
    : title
      ? t("preview.playAudioTitledLabel", { title })
      : t("preview.playAudioLabel");
  const failed = () => setState("failed");
  return (
    <article
      className="lr-preview is-large is-media"
      aria-label={t("preview.label", { name })}
    >
      <div className="lr-preview-text">
        <span className="lr-preview-site">{host}</span>
        <a
          href={preview.url}
          target="_blank"
          rel="noopener noreferrer nofollow"
          onClick={confirmLeaving}
          className="lr-preview-title"
          title={name}
        >
          {name}
        </a>
        <p className="lr-preview-note">{t("preview.loadsFrom", { host })}</p>
      </div>
      {state === "ready" ? (
        <button
          type="button"
          className="lr-preview-media-play"
          aria-label={label}
          onClick={() => setState("playing")}
        >
          <span aria-hidden>▶</span>
        </button>
      ) : state === "playing" ? (
        video ? (
          <video
            className="lr-preview-media"
            src={preview.url}
            controls
            autoPlay
            playsInline
            preload="metadata"
            aria-label={name}
            onError={failed}
          />
        ) : (
          <audio
            className="lr-preview-media"
            src={preview.url}
            controls
            autoPlay
            preload="metadata"
            aria-label={name}
            onError={failed}
          />
        )
      ) : (
        <p className="lr-preview-note" role="status">
          {t("preview.mediaFailed")}
        </p>
      )}
      <RemoveButton onRemove={onRemove} />
    </article>
  );
}

function PageCard({ preview, onRemove }: CardProps) {
  const t = useT(chat);
  const openImage = useContext(OpenImage);
  // The stored picture can be gone (expired, or the store was reset): the
  // card then goes on as text instead of showing a broken image.
  const [imageFailed, setImageFailed] = useState(false);
  const image = imageFailed ? undefined : preview.image;
  const video = preview.youtube_id !== undefined;
  const large =
    video || (image !== undefined && image.width >= LARGE_IMAGE_MIN_WIDTH);
  const name = preview.title ?? hostOf(preview.url);
  return (
    <article
      className={`lr-preview${large ? " is-large" : ""}${video ? " is-video" : ""}`}
      aria-label={t("preview.label", { name })}
    >
      <div className="lr-preview-text">
        <span className="lr-preview-site">
          {preview.site_name ?? hostOf(preview.url)}
        </span>
        {preview.title ? (
          <a
            href={preview.url}
            target="_blank"
            rel="noopener noreferrer nofollow"
            onClick={confirmLeaving}
            className="lr-preview-title"
            title={preview.title}
          >
            {preview.title}
          </a>
        ) : null}
        {preview.description ? (
          <p className="lr-preview-description" title={preview.description}>
            {preview.description}
          </p>
        ) : null}
      </div>
      {preview.youtube_id ? (
        <YouTubePlayer
          id={preview.youtube_id}
          title={preview.title}
          image={image?.url}
          onImageError={() => setImageFailed(true)}
        />
      ) : image ? (
        <button
          type="button"
          className="lr-preview-image"
          aria-label={t("preview.enlargeLabel", { name })}
          title={t("preview.enlarge")}
          onClick={() =>
            openImage({
              id: `preview:${preview.url}`,
              src: image.url,
              filename: name,
            })
          }
        >
          <img
            src={image.url}
            width={image.width}
            height={image.height}
            alt=""
            loading="lazy"
            decoding="async"
            onError={() => setImageFailed(true)}
          />
        </button>
      ) : null}
      <RemoveButton onRemove={onRemove} />
    </article>
  );
}

function YouTubePlayer({
  id,
  title,
  image,
  onImageError,
}: {
  id: string;
  title?: string;
  image?: string;
  onImageError: () => void;
}) {
  const t = useT(chat);
  const [playing, setPlaying] = useState(false);
  if (playing)
    return (
      <div className="lr-preview-video">
        <iframe
          src={`https://www.youtube-nocookie.com/embed/${id}?autoplay=1`}
          title={title ?? t("preview.youtubeTitle")}
          allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
          allowFullScreen
          referrerPolicy="strict-origin-when-cross-origin"
        />
      </div>
    );
  return (
    <button
      type="button"
      className="lr-preview-video"
      aria-label={
        title ? t("preview.playTitledLabel", { title }) : t("preview.playLabel")
      }
      onClick={() => setPlaying(true)}
    >
      {image ? (
        <img
          src={image}
          alt=""
          loading="lazy"
          decoding="async"
          onError={onImageError}
        />
      ) : null}
      <span className="lr-preview-play" aria-hidden>
        ▶
      </span>
    </button>
  );
}
