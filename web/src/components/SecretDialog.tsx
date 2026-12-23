import { useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { copyText } from "../servers/clipboard.ts";
import { FormError } from "./FormError.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { CopyButton } from "./ui/CopyButton.tsx";
import { Input } from "./ui/Input.tsx";
import "./invite.css";

/** The one time a secret shows (a bot's token, a webhook's address). Closing
 * it uncopied asks first. */
export function SecretDialog({
  value,
  title,
  lead,
  field,
  copy,
  copyFailed,
  onClose,
}: {
  /** `null` while there is none to show. */
  value: string | null;
  title: string;
  lead: string;
  field: string;
  copy: string;
  copyFailed: string;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const close = () => {
    setFailed(false);
    onClose();
  };
  return (
    <Modal
      open={value !== null}
      onClose={close}
      title={title}
      dirty={value !== null && copied !== value}
    >
      {value !== null ? (
        <div className="flex flex-col gap-5">
          <p>{lead}</p>
          <div className="invite-panel__link">
            <Input
              readOnly
              value={value}
              aria-label={field}
              onFocus={(event) => event.currentTarget.select()}
              onCopy={() => setCopied(value)}
              className="invite-panel__url"
            />
            <CopyButton
              onCopy={async () => {
                const done = await copyText(value);
                setFailed(!done);
                if (done) setCopied(value);
                return done;
              }}
            >
              {copy}
            </CopyButton>
          </div>
          <FormError message={failed ? copyFailed : null} />
          <div className="settings-actions">
            <Button variant="primary" onClick={close}>
              {t("secret.done")}
            </Button>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
