import { useEffect, useRef, useState } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { fitFiles } from "../messages/attachmentFit.ts";
import { moveMarks } from "../messages/pictures.ts";
import {
  inferContentType,
  isImageType,
  validateAttachment,
  validateAttachmentSet,
  type AttachmentLimits,
} from "../messages/rules.ts";

type Held = {
  files: readonly File[];
  previews: ReadonlyMap<File, string>;
  /** The files left out last, and why. */
  note: string | null;
};

const NONE: Held = { files: [], previews: new Map(), note: null };

/** The files of a post that is being written, with the pictures to show. */
export function usePostFiles(limits: AttachmentLimits) {
  const [held, setHeld] = useState(NONE);
  const urls = useRef(held.previews);
  useEffect(() => {
    urls.current = held.previews;
  }, [held.previews]);
  useEffect(
    () => () => {
      for (const url of urls.current.values()) URL.revokeObjectURL(url);
    },
    [],
  );
  return {
    ...held,
    add: (next: readonly File[], folders: number) => {
      const { kept: files, notes } = fitFiles(held.files, next, limits);
      if (folders > 0) notes.unshift(translate(chat, "composer.folder"));
      const previews = new Map(held.previews);
      for (const file of files)
        if (!previews.has(file) && isImageType(inferContentType(file)))
          previews.set(file, URL.createObjectURL(file));
      const note = notes.length > 0 ? notes.join(" ") : null;
      setHeld({ files, previews, note });
    },
    /** Puts an edited picture in the place of `file`; says why it cannot. */
    replace: (file: File, edited: File): string | null => {
      const files = held.files.map((other) =>
        other === file ? edited : other,
      );
      const over =
        validateAttachment({ name: edited.name, size: edited.size }, limits) ??
        validateAttachmentSet(files, limits);
      if (over) return fieldMessage(over.field, over.code, limits);
      moveMarks(file, edited);
      const previews = new Map(held.previews);
      URL.revokeObjectURL(previews.get(file) ?? "");
      previews.delete(file);
      previews.set(edited, URL.createObjectURL(edited));
      setHeld({ files, previews, note: null });
      return null;
    },
    remove: (index: number) => {
      const previews = new Map(held.previews);
      const file = held.files[index];
      const url = file && previews.get(file);
      if (url) {
        URL.revokeObjectURL(url);
        previews.delete(file);
      }
      setHeld({
        files: held.files.filter((_, at) => at !== index),
        previews,
        note: null,
      });
    },
  };
}
