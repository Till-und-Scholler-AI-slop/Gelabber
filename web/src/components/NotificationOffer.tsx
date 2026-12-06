// The offer to turn notifications on (pwa/notificationOffer.ts, GEL-201): a
// card in the notices under the top bar (on a phone at the bottom, over the
// composer; GEL-514) after the first direct message or mention while they
// are off. It waits while a call is joined. After the
// answer it says for a moment that notifications are on, or where to allow
// them once the browser blocked them.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  acceptNotificationOffer,
  askedKey,
  closeNotificationOffer,
  deferNotificationOffer,
  dropNotificationOffer,
  isOfferAnswer,
  useNotificationOffer,
  type OfferPhase,
} from "../pwa/notificationOffer.ts";
import { useNotificationPermission } from "../pwa/permission.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { Button } from "./ui/Button.tsx";
import { useLastOpen, usePresence } from "./ui/usePresence.ts";
import "./notificationOffer.css";

export function NotificationOffer({ userId }: { userId: string }) {
  const mine = useNotificationOffer((offer) => offer.userId === userId);
  const phase = useNotificationOffer((offer) => offer.phase);
  const inCall = useVoice((voice) => voice.status === "joined");
  const permission = useNotificationPermission();
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  // Answered in another tab of this browser: it goes here too.
  useEffect(() => {
    const answered = (event: StorageEvent) => {
      if (event.key === askedKey(userId) && isOfferAnswer(event.newValue))
        dropNotificationOffer(userId);
    };
    window.addEventListener("storage", answered);
    return () => window.removeEventListener("storage", answered);
  }, [userId]);
  return (
    <NotificationOfferView
      show={mine && !inCall}
      phase={phase}
      // Already allowed, only the switch is off: no prompt follows.
      prompts={permission !== "granted"}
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
      onDismiss={() => deferNotificationOffer(userId)}
      onClose={() => closeNotificationOffer(userId)}
    />
  );
}

export function NotificationOfferView({
  show,
  phase = "offer",
  prompts = true,
  pending = false,
  failed = false,
  onAccept,
  onDismiss,
  onClose = () => {},
}: {
  show: boolean;
  phase?: OfferPhase;
  /** The browser asks next: the text says so. */
  prompts?: boolean;
  pending?: boolean;
  failed?: boolean;
  onAccept: () => void;
  onDismiss: () => void;
  onClose?: () => void;
}) {
  const t = useT(notifications);
  const tc = useT(common);
  const card = useRef<HTMLElement>(null);
  // It slides away instead of vanishing (GEL-514), with what it said.
  const presence = usePresence(show, card);
  // The button that was clicked goes with the answer: the focus stays in
  // the card instead of falling back to the page.
  useEffect(() => {
    if (phase !== "offer" && document.activeElement === document.body)
      card.current?.focus();
  }, [phase]);
  const [shownPhase, text] = useLastOpen(show, [
    phase,
    phase === "on"
      ? t("offer.on")
      : phase === "blocked"
        ? t("offer.blocked")
        : t(prompts ? "offer.text" : "offer.textAllowed"),
  ] as const);
  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    if (phase === "offer") onDismiss();
    else onClose();
  };
  return (
    <>
      {/* Only the sentence is announced, not the buttons with it. */}
      <p role="status" className="gel-offer__announce">
        {show ? text : null}
      </p>
      {presence.mounted ? (
        <section
          ref={card}
          tabIndex={-1}
          className="gel-offer"
          data-state={presence.state}
          inert={presence.state === "closed"}
          aria-label={t("offer.region")}
          onKeyDown={escape}
        >
          <p>{text}</p>
          {failed && shownPhase === "offer" ? (
            <p role="alert">{t("offer.failed")}</p>
          ) : null}
          {shownPhase === "on" ? null : (
            <div className="gel-offer__actions">
              {shownPhase === "offer" ? (
                <>
                  <Button size="sm" variant="ghost" onClick={onDismiss}>
                    {t("offer.dismiss")}
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    pending={pending}
                    // The browser's question may show elsewhere: the
                    // button says what it waits for (GEL-514).
                    pendingLabel={t("offer.waiting")}
                    onClick={onAccept}
                  >
                    {t("offer.accept")}
                  </Button>
                </>
              ) : (
                <Button size="sm" variant="ghost" onClick={onClose}>
                  {tc("close")}
                </Button>
              )}
            </div>
          )}
        </section>
      ) : null}
    </>
  );
}
