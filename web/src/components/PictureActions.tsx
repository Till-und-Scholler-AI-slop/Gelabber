import type { UseMutationResult } from "@tanstack/react-query";
import { useRef, useState, type ChangeEvent } from "react";

import { ApiError } from "../api/client.ts";
import {
  AvatarImageError,
  avatarImageMessage,
  loadImage,
  renderCrop,
  type CropRect,
  type CropTarget,
} from "../auth/avatarImage.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { ImageCropDialog } from "./ImageCropDialog.tsx";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";

/** Uploads or removes a picture in the server settings (the server's own, a
 * bot's). Either applies at once, like the profile avatar. */
export function PictureActions({
  picture,
  shown,
  target,
  upload,
  pickLabel,
}: {
  /** Saves the picture, or with `null` removes it. */
  picture: Pick<
    UseMutationResult<unknown, Error, Blob | null>,
    "mutate" | "isPending"
  >;
  /** There is a picture to remove. */
  shown: boolean;
  target: CropTarget;
  upload: string;
  pickLabel: string;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const picker = useRef<HTMLInputElement>(null);
  const status = useInlineStatus();
  const [removing, setRemoving] = useState(false);
  // A picked picture waits in the crop dialog; only "Anwenden" uploads it.
  const [picked, setPicked] = useState<ImageBitmap | null>(null);
  const save = (image: Blob | null) => {
    status.clear();
    setRemoving(image === null);
    picture.mutate(image, {
      onSuccess: () => status.show({ tone: "success", message: tc("saved") }),
      onError: (error) =>
        status.show({
          tone: "error",
          message:
            error instanceof AvatarImageError
              ? avatarImageMessage(error)
              : error instanceof ApiError
                ? apiErrorMessage(error)
                : tc("notSaved"),
        }),
    });
  };
  const failed = (error: unknown) => {
    if (!(error instanceof AvatarImageError)) throw error;
    status.show({ tone: "error", message: avatarImageMessage(error) });
  };
  const onPick = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file || picture.isPending) return;
    try {
      setPicked(await loadImage(file));
    } catch (error) {
      failed(error);
    }
  };
  const onApply = async (crop: CropRect) => {
    if (!picked || picture.isPending) return;
    setPicked(null);
    try {
      save(await renderCrop(picked, crop, target));
    } catch (error) {
      failed(error);
    } finally {
      picked.close();
    }
  };
  const onCancel = () => {
    picked?.close();
    setPicked(null);
  };
  return (
    <>
      <div className="settings-actions">
        <Button
          size="sm"
          onClick={() => picker.current?.click()}
          disabled={picture.isPending}
          pending={picture.isPending && !removing}
          pendingLabel={t("icon.uploading")}
        >
          {upload}
        </Button>
        {shown ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => save(null)}
            disabled={picture.isPending}
            pending={picture.isPending && removing}
            pendingLabel={t("icon.removing")}
          >
            {tc("remove")}
          </Button>
        ) : null}
        <InlineStatus status={status.status} />
      </div>
      <input
        ref={picker}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        hidden
        aria-label={pickLabel}
        onChange={(event) => void onPick(event)}
      />
      <ImageCropDialog
        image={picked}
        target={target}
        onApply={(crop) => void onApply(crop)}
        onCancel={onCancel}
      />
    </>
  );
}
