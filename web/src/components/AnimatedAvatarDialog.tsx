// "Animiertes Profilbild" (GEL-330): a picked animated GIF or WebP is not
// cropped. Within the API's limits it is used as it is; outside them only
// its first frame can be, through the crop dialog (ImageCropDialog.tsx).

import { ANIMATED_AVATAR_LIMITS } from "../auth/animatedImage.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { Avatar } from "./Avatar.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import "./imageCrop.css";

/** A picked animated picture; `preview` is an object URL of `file`. */
export type AnimatedPick = { file: Blob; fits: boolean; preview: string };

export function AnimatedAvatarDialog({
  pick,
  id,
  name,
  onUpload,
  onFirstFrame,
  onCancel,
}: {
  /** Null keeps the dialog closed. */
  pick: AnimatedPick | null;
  /** Whose picture it becomes: their account id and name. */
  id: string;
  name: string;
  onUpload: () => void;
  onFirstFrame: () => void;
  onCancel: () => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  return (
    <Modal
      open={pick !== null}
      onClose={onCancel}
      title={t("profile.animated.title")}
      footer={
        <>
          <Button variant="ghost" onClick={onCancel}>
            {tc("cancel")}
          </Button>
          {pick?.fits === false ? (
            <Button variant="primary" onClick={onFirstFrame}>
              {t("profile.animated.firstFrame")}
            </Button>
          ) : (
            <Button variant="primary" onClick={onUpload}>
              {tc("apply")}
            </Button>
          )}
        </>
      }
    >
      {pick ? (
        <div className="animated-avatar">
          <Avatar
            id={id}
            name={name}
            url={pick.preview}
            size="hero"
            animate="always"
            decorative
          />
          {pick.fits ? (
            <p>{t("profile.animated.uncropped")}</p>
          ) : (
            <>
              <p>
                {t("profile.animated.outside", {
                  side: ANIMATED_AVATAR_LIMITS.side,
                  megabytes: ANIMATED_AVATAR_LIMITS.bytes / (1024 * 1024),
                  frames: ANIMATED_AVATAR_LIMITS.frames,
                })}
              </p>
              <p>{t("profile.animated.offer")}</p>
            </>
          )}
        </div>
      ) : null}
    </Modal>
  );
}
