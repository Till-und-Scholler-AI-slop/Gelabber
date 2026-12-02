// The one-time offer to turn notifications on (pwa/notificationOffer.ts,
// GEL-201): a card under the top bar after the first direct message or
// mention while they are off. It stays until it is answered; the answer
// holds for the account in this browser.

import { useEffect, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  acceptNotificationOffer,
  askedKey,
  dismissNotificationOffer,
  useNotificationOffer,
} from "../pwa/notificationOffer.ts";
import { Button } from "./ui/Button.tsx";
import "./notificationOffer.css";

export function NotificationOffer({ userId }: { userId: string }) {
  const show = useNotificationOffer((offer) => offer.userId === userId);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  // Answered in another tab of this browser: it goes here too.
  useEffect(() => {
    const answered = (event: StorageEvent) => {
      if (event.key === askedKey(userId) && event.newValue === "1")
        dismissNotificationOffer(userId);
    };
    window.addEventListener("storage", answered);
    return () => window.removeEventListener("storage", answered);
  }, [userId]);
  return (
    <NotificationOfferView
      show={show}
      pending={pending}
      failed={failed}
      onAccept={() => {
        setPending(true);
        setFailed(false);
        // Straight from the click: browsers only ask on a user gesture.
        acceptNotificationOffer(userId)
          .catch(() => setFailed(true))
          .finally(() => setPending(false));
      }}
      onDismiss={() => dismissNotificationOffer(userId)}
    />
  );
}

export function NotificationOfferView({
  show,
  pending = false,
  failed = false,
  onAccept,
  onDismiss,
}: {
  show: boolean;
  pending?: boolean;
  failed?: boolean;
  onAccept: () => void;
  onDismiss: () => void;
}) {
  const t = useT(notifications);
  // The region stays in the page, so a screen reader hears the offer come.
  return (
    <div role="status" className="gel-offer">
      {show ? (
        <div className="gel-offer__card">
          <p>{t("offer.text")}</p>
          {failed ? <p role="alert">{t("offer.failed")}</p> : null}
          <div className="gel-offer__actions">
            <Button size="sm" variant="ghost" onClick={onDismiss}>
              {t("offer.dismiss")}
            </Button>
            <Button
              size="sm"
              variant="primary"
              pending={pending}
              onClick={onAccept}
            >
              {t("offer.accept")}
            </Button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
