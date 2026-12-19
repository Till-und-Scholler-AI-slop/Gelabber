import type { ReactNode } from "react";

import { attachmentUrl, thumbnailUrl } from "../messages/api.ts";
import { formatSize, isImageType } from "../messages/rules.ts";
import type { Attachment } from "../messages/types.ts";

/** A file as a chip names it: a picture's preview, its name and its size. */
export function FileSummary({
  file,
  name = file.filename,
  note = formatSize(file.size),
  children,
}: {
  file: Attachment;
  name?: ReactNode;
  note?: string;
  /** Below the size. */
  children?: ReactNode;
}) {
  return (
    <>
      {isImageType(file.content_type) ? (
        <img
          src={
            file.thumbnail ? thumbnailUrl(file.id, 400) : attachmentUrl(file.id)
          }
          alt=""
        />
      ) : null}
      <div>
        <p>{name}</p>
        <p>{note}</p>
        {children}
      </div>
    </>
  );
}
