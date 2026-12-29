// "Bild bearbeiten" (GEL-345): crops a picture in the composer's tray, freely
// or to a square, and turns it, on the stage of ImageCropDialog.

import { useEffect, useId, useRef, useState } from "react";

import { cropRect } from "../auth/avatarImage.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import {
  isUntouched,
  PICTURE_ZOOM_MAX,
  squareIn,
  turnedSize,
  turnRight,
  untouched,
  zoomOf,
  type PictureEdit,
} from "../messages/pictureCrop.ts";
import { editPicture, openPicture } from "../messages/pictures.ts";
import { RotateIcon } from "./Icons.tsx";
import { CropStage, CropZoom, type Change } from "./ImageCropDialog.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { ChipGroup } from "./ui/ChipGroup.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import "./imageCrop.css";

export function PictureEditor({
  file,
  onApply,
  onApplied,
  onClose,
}: {
  file: File;
  /** Takes the edited picture; why it cannot, or null. */
  onApply: (edited: File) => string | null;
  /** The edited picture was taken and the editor is off the page, which can
   * take the focus again. */
  onApplied?: () => void;
  onClose: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const hintId = useId();
  const [image, setImage] = useState<ImageBitmap | null>(null);
  const [edit, setEdit] = useState<PictureEdit | null>(null);
  const [changed, setChanged] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let closed = false;
    let opened: ImageBitmap | undefined;
    openPicture(file).then(
      (picture) => {
        opened = picture.image;
        if (closed) return opened.close();
        setImage(picture.image);
        setEdit(picture.edit ?? untouched(picture.image));
      },
      () => {
        if (!closed) setError(translate(chat, "picture.unreadable"));
      },
    );
    return () => {
      closed = true;
      opened?.close();
    };
  }, [file]);

  const applied = useRef<(() => void) | undefined>(undefined);
  useEffect(() => () => applied.current?.(), []);

  const patch = (next: (edit: PictureEdit) => PictureEdit) => {
    setChanged(true);
    setError(null);
    setEdit((current) => current && next(current));
  };
  const apply = async () => {
    if (!image || !edit || busy) return;
    if (!changed) return onClose();
    setBusy(true);
    try {
      const refused = onApply(await editPicture(file, image, edit));
      if (refused === null) {
        applied.current = onApplied;
        return onClose();
      }
      setError(refused);
    } catch {
      setError(t("picture.unreadable"));
    }
    setBusy(false);
  };

  const source = image && edit ? turnedSize(image, edit.turns) : null;
  const zoom = source && edit ? zoomOf(source, edit.crop) : 1;
  const change = (next: Change) =>
    patch((current) => {
      if (!image) return current;
      const { crop, turns } = current;
      const { width, height } = turnedSize(image, turns);
      const view = next(
        {
          zoom: zoomOf({ width, height }, crop),
          cx: crop.x + crop.width / 2,
          cy: crop.y + crop.height / 2,
        },
        crop,
      );
      return {
        ...current,
        crop: cropRect(
          width,
          height,
          crop.width,
          crop.height,
          view,
          PICTURE_ZOOM_MAX,
        ),
      };
    });

  return (
    <Modal
      open
      onClose={onClose}
      title={t("picture.edit")}
      dirty={changed}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            variant="primary"
            disabled={!image || busy}
            onClick={() => void apply()}
          >
            {tc("apply")}
          </Button>
        </>
      }
    >
      <div className="image-crop image-crop--picture">
        {image && edit ? (
          <>
            <div
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                void apply();
              }}
            >
              <CropStage
                image={image}
                turns={edit.turns}
                target={{ ...edit.crop, shape: "rect" }}
                rect={edit.crop}
                zoom={zoom}
                change={change}
                onCrop={
                  edit.square
                    ? undefined
                    : (crop) => patch((current) => ({ ...current, crop }))
                }
                label={tc("crop.stage")}
                describedBy={hintId}
              />
            </div>
            <p id={hintId} className="sr-only">
              {tc("crop.stageHint")}
            </p>
            <div className="image-crop__tools">
              <ChipGroup
                label={t("picture.shape")}
                value={edit.square ? "square" : "free"}
                options={[
                  { value: "free", label: t("picture.free") },
                  { value: "square", label: t("picture.square") },
                ]}
                onChange={(shape) =>
                  patch((current) =>
                    shape === "square"
                      ? {
                          ...current,
                          square: true,
                          crop: squareIn(current.crop),
                        }
                      : { ...current, square: false },
                  )
                }
              />
              <IconButton
                label={t("picture.turn")}
                icon={<RotateIcon size={18} />}
                variant="secondary"
                onClick={() => patch((current) => turnRight(image, current))}
              />
              <Button
                size="sm"
                variant="ghost"
                disabled={isUntouched(image, edit)}
                onClick={() => patch(() => untouched(image))}
              >
                {t("picture.reset")}
              </Button>
            </div>
            <CropZoom zoom={zoom} max={PICTURE_ZOOM_MAX} change={change} />
          </>
        ) : error ? null : (
          <div className="image-crop__stage" />
        )}
        {error ? (
          <p role="alert" className="ui-field-error">
            {error}
          </p>
        ) : null}
      </div>
    </Modal>
  );
}
