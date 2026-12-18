import { useEffect, useEffectEvent, useState } from "react";

import { ApiError } from "../api/client.ts";
import {
  approveDeviceUrl,
  DEFAULT_CLOCK,
  formatDeviceCode,
  runDeviceSignIn,
  startDeviceSignIn,
  type DeviceSignInDeps,
  type DeviceSignInTicket,
} from "../auth/deviceSignIn.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { pollDeviceSignIn } from "../auth/session.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { FormError } from "../components/FormError.tsx";
import { QrCode } from "../components/QrCode.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";

const DEVICE_SIGN_IN: DeviceSignInDeps = {
  start: startDeviceSignIn,
  poll: pollDeviceSignIn,
  ...DEFAULT_CLOCK,
};

type PanelState =
  | { kind: "loading" }
  | { kind: "code"; ticket: DeviceSignInTicket }
  /** Nobody approved the last codes; a new one only on request. */
  | { kind: "stopped" }
  | { kind: "failed"; message: string };

/**
 * "Mit anderem Gerät anmelden" (GEL-266): a code and its QR code for a
 * signed-in device to approve, a new one when it expires, and the sign-in
 * once it was approved. Asking stops when the panel closes.
 */
export function DeviceSignInPanel({
  onSignedIn,
  onClose,
}: {
  onSignedIn: () => void;
  onClose: () => void;
}) {
  const t = useT(auth);
  const tc = useT(common);
  const heading = useFocusOnMount<HTMLHeadingElement>();
  const [state, setState] = useState<PanelState>({ kind: "loading" });
  // Bumped by "Neuen Code anzeigen" and "Erneut versuchen".
  const [round, setRound] = useState(0);
  const signedIn = useEffectEvent(onSignedIn);

  useEffect(() => {
    const controller = new AbortController();
    runDeviceSignIn(
      DEVICE_SIGN_IN,
      (ticket) => setState({ kind: "code", ticket }),
      controller.signal,
    ).then(
      (result) => {
        if (result === "stopped") setState({ kind: "stopped" });
        else signedIn();
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        setState({
          kind: "failed",
          message:
            error instanceof ApiError
              ? apiErrorMessage(error)
              : errorMessage("internal"),
        });
      },
    );
    return () => controller.abort();
  }, [round]);

  const again = () => {
    setState({ kind: "loading" });
    setRound((value) => value + 1);
  };

  return (
    <div className="device-sign-in">
      <h1 ref={heading} tabIndex={-1}>
        {t("deviceSignIn.open")}
      </h1>
      <p className="auth-lead">{t("deviceSignIn.lead")}</p>
      {state.kind === "code" ? (
        <div className="device-sign-in__code">
          <QrCode
            text={approveDeviceUrl(window.location.origin, state.ticket.code)}
            label={t("deviceSignIn.qr")}
          />
          {/* A new code is read out when it replaces the old one. */}
          <p className="device-sign-in__value" aria-live="polite">
            {formatDeviceCode(state.ticket.code)}
          </p>
          <p className="auth-quiet">{t("deviceSignIn.renews")}</p>
        </div>
      ) : state.kind === "loading" ? (
        <p role="status" className="device-sign-in__state auth-quiet">
          {t("deviceSignIn.loading")}
        </p>
      ) : (
        <div className="device-sign-in__state">
          {state.kind === "stopped" ? (
            <p role="status">{t("deviceSignIn.stopped")}</p>
          ) : (
            <FormError message={state.message} />
          )}
          <Button onClick={again}>
            {state.kind === "stopped"
              ? t("deviceSignIn.again")
              : tc("tryAgain")}
          </Button>
        </div>
      )}
      <p className="auth-footer">
        <button type="button" className="auth-link" onClick={onClose}>
          {t("page.backToSignIn")}
        </button>
      </p>
    </div>
  );
}
