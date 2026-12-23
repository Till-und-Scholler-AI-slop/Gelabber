import { useEffect, useState } from "react";

import { isEditable } from "../messages/pictures.ts";

/** Whether PictureEditor opens `file`; no until that is known. */
export function useEditable(file: File): boolean {
  const [known, setKnown] = useState<{ file: File; editable: boolean }>();
  useEffect(() => {
    let current = true;
    void isEditable(file).then((editable) => {
      if (current) setKnown({ file, editable });
    });
    return () => {
      current = false;
    };
  }, [file]);
  return known?.file === file && known.editable;
}
