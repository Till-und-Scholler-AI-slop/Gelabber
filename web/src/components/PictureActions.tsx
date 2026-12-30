import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { usePictureEdit } from "./usePictureEdit.tsx";

/** The buttons for the picture of a bot or a webhook, which applies at
 * once. */
export function PictureActions({
  shown,
  upload,
  ...edited
}: Parameters<typeof usePictureEdit>[0] & {
  /** There is a picture to remove. */
  shown: boolean;
  upload: string;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const picture = usePictureEdit(edited);
  return (
    <>
      <div className="settings-actions">
        <Button
          size="sm"
          onClick={picture.open}
          disabled={picture.pending}
          pending={picture.pending && !picture.removing}
          pendingLabel={t("icon.uploading")}
        >
          {upload}
        </Button>
        {shown ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={picture.remove}
            disabled={picture.pending}
            pending={picture.removing}
            pendingLabel={t("icon.removing")}
          >
            {tc("remove")}
          </Button>
        ) : null}
        <InlineStatus status={picture.status} />
      </div>
      {picture.parts}
    </>
  );
}
