import type { UseMutationResult } from "@tanstack/react-query";
import { useRef, useState, type ChangeEvent, type ReactNode } from "react";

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
import { ImageCropDialog } from "./ImageCropDialog.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";

/** Uploads or removes a picture that applies at once: a server's own, a
 * bot's or a webhook's. */
export function usePictureEdit({
  picture,
  target,
  pickLabel,
}: {
  /** Saves the picture, or with `null` removes it. */
  picture: Pick<
    UseMutationResult<unknown, Error, Blob | null>,
    "mutate" | "isPending"
  >;
  target: CropTarget;
  /** Names the file chooser. */
  pickLabel: string;
}): {
  /** Opens the file chooser. */
  open: () => void;
  /** Goes the way of a chosen file, for a dropped one. */
  take: (file: File) => void;
  remove: () => void;
  pending: boolean;
  removing: boolean;
  status: ReturnType<typeof useInlineStatus>["status"];
  /** The file chooser and the crop dialog, outside of any form. */
  parts: ReactNode;
} {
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
  const take = (file: File) => {
    if (picture.isPending) return;
    void loadImage(file).then(setPicked, failed);
  };
  const onPick = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) take(file);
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
  return {
    open: () => picker.current?.click(),
    take,
    remove: () => save(null),
    pending: picture.isPending,
    removing: picture.isPending && removing,
    status: status.status,
    parts: (
      <>
        <input
          ref={picker}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          hidden
          aria-label={pickLabel}
          onChange={onPick}
        />
        <ImageCropDialog
          image={picked}
          target={target}
          onApply={(crop) => void onApply(crop)}
          onCancel={onCancel}
        />
      </>
    ),
  };
}
