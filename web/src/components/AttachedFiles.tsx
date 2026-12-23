import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { fileNameOf } from "../messages/fileName.ts";
import { formatSize } from "../messages/rules.ts";
import { isSpoiler } from "../messages/spoilers.ts";
import { CloseIcon, PencilIcon } from "./Icons.tsx";
import { useEditable } from "./useEditable.ts";
import "./chat.css";

/** The files of a message before it is sent: each is edited or taken away. */
export function AttachedFiles({
  files,
  previews,
  onEdit,
  onCrop,
  onRemove,
}: {
  files: readonly File[];
  /** The addresses of the pictures. */
  previews: ReadonlyMap<File, string>;
  /** Its host shows the `AttachmentDialog`, outside a form around this. */
  onEdit: (file: File) => void;
  /** Its host shows the `PictureEditor` for a picture that was tapped. */
  onCrop: (file: File) => void;
  onRemove: (index: number) => void;
}) {
  const t = useT(chat);
  return (
    <ul
      className="lr-composer-attachments"
      aria-label={t("composer.attachmentsLabel")}
    >
      {files.map((attached, index) => {
        const preview = previews.get(attached);
        const name = fileNameOf(attached);
        return (
          <li
            key={`${index}:${attached.name}:${attached.size}:${attached.lastModified}`}
            className="lr-composer-attachment"
          >
            {preview ? (
              <TrayPicture
                file={attached}
                preview={preview}
                onEdit={() => onCrop(attached)}
              />
            ) : null}
            <div>
              <p>{name}</p>
              <p>
                {formatSize(attached.size)}
                {isSpoiler(attached) ? ` · ${t("attachment.spoiler")}` : null}
              </p>
            </div>
            <button
              type="button"
              onClick={() => onEdit(attached)}
              aria-label={`${t("composer.editFile")}: ${name}`}
              title={t("composer.editFile")}
            >
              <PencilIcon size={14} />
            </button>
            <button
              type="button"
              onClick={() => onRemove(index)}
              aria-label={t("composer.removeFileLabel", { name })}
              title={t("composer.removeFile")}
            >
              <CloseIcon size={14} />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** A picture in the tray; a tap edits it, where that is possible. */
function TrayPicture({
  file,
  preview,
  onEdit,
}: {
  file: File;
  preview: string;
  onEdit: () => void;
}) {
  const t = useT(chat);
  const picture = <img src={preview} alt="" />;
  if (!useEditable(file)) return picture;
  return (
    <button
      type="button"
      className="lr-composer-picture"
      aria-label={`${t("picture.edit")}: ${fileNameOf(file)}`}
      title={t("picture.edit")}
      onClick={onEdit}
    >
      {picture}
    </button>
  );
}
