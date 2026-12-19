import { ImageLightbox } from "./ImageLightbox.tsx";
import type { Viewed } from "./openViewer.ts";
import { TextFileDialog } from "./TextFileDialog.tsx";

/** Shows a picture or a text file at full size, or nothing. */
export function Viewer({
  viewed,
  onClose,
  onJump,
  fallbackFocus,
}: {
  viewed: Viewed | null;
  onClose: () => void;
  onJump?: (messageId: string) => void;
  /** Takes the focus when what opened it is gone. */
  fallbackFocus?: () => void;
}) {
  return (
    <>
      {viewed && "image" in viewed ? (
        <ImageLightbox
          key={viewed.image.id}
          image={viewed.image}
          gallery={viewed.gallery}
          from={viewed.from}
          onClose={onClose}
          onJump={onJump}
          fallbackFocus={fallbackFocus}
        />
      ) : null}
      <TextFileDialog
        file={viewed && "file" in viewed ? viewed.file : null}
        onClose={onClose}
        fallbackFocus={fallbackFocus}
      />
    </>
  );
}
