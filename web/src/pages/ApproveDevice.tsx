// Einstellungen → Sicherheit → "Gerät anmelden" (GEL-266): the code a new
// device shows, typed or scanned, the device it belongs to, and the
// approval, with the two-factor code or a passkey while two-factor sign-in
// is on.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type FormEvent,
} from "react";

import { serverNow } from "../api/client.ts";
import {
  approvalCodeOf,
  approveDevice,
  deviceCodeRefused,
  formatDeviceCode,
  lookupDevice,
  parseDeviceCode,
  scannedDeviceCode,
  startApprovalPasskey,
  type ApprovalProof,
  type DeviceCode,
  type WaitingDevice,
  wait,
} from "../auth/deviceSignIn.ts";
import { deviceLabel, sessionsKey } from "../auth/devices.ts";
import { forgetLinkToken } from "../auth/mail.ts";
import {
  getPasskey,
  PasskeyPromptError,
  passkeysSupported,
} from "../auth/passkeys.ts";
import { fieldMessage } from "../auth/rules.ts";
import { StepUpCodeField } from "../auth/StepUpCodeField.tsx";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useStepUpCode } from "../auth/useStepUpCode.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { CameraIcon, KeyIcon } from "../components/Icons.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { common } from "../i18n/catalogs/common.ts";
import { formatRelative } from "../i18n/format.ts";

/** "Gerät anmelden", a row of the signed-in devices. Opened from a scanned
 * QR code (`/approve-device`), the dialog is open with its code. */
export function SignInDeviceRow({ userId }: { userId: string }) {
  const t = useT(account);
  const [linked] = useState(() =>
    typeof window === "undefined" ? null : approvalCodeOf(window.location.hash),
  );
  const [open, setOpen] = useState(linked !== null);
  // Each opening starts over; the closing dialog keeps its last content.
  const [opening, setOpening] = useState(0);
  useEffect(() => {
    if (linked) forgetLinkToken();
  }, [linked]);
  return (
    <ActionRow
      title={t("approve.title")}
      hint={t("approve.hint")}
      status={null}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          onClick={() => {
            setOpening((value) => value + 1);
            setOpen(true);
          }}
        >
          {t("approve.title")}
        </Button>
      )}
    >
      <ApproveDeviceDialog
        key={opening}
        userId={userId}
        open={open}
        linked={opening === 0 ? linked : null}
        onClose={() => setOpen(false)}
      />
    </ActionRow>
  );
}

type Step =
  | { kind: "enter" }
  | { kind: "confirm"; code: DeviceCode; device: WaitingDevice }
  | { kind: "done" };

/**
 * Type or scan the code, see the device, approve it. A code that is wrong,
 * expired or approved already goes back to the code field; a wrong
 * two-factor code stays at its field; five wrong codes in a row block for
 * a quarter of an hour, which the button counts down.
 */
export function ApproveDeviceDialog({
  userId,
  open,
  linked,
  onClose,
}: {
  userId: string;
  open: boolean;
  /** The code of a scanned QR code, looked up at once. */
  linked: DeviceCode | null;
  onClose: () => void;
}) {
  const t = useT(account);
  const tc = useT(common);
  const queryClient = useQueryClient();
  const form = useRef<HTMLFormElement>(null);
  const { errors, clear, clearField, setFields, setForm, fromError, cooldown } =
    useFormErrors(form);
  const [step, setStep] = useState<Step>({ kind: "enter" });
  const [typed, setTyped] = useState(linked ? formatDeviceCode(linked) : "");
  const [scanning, setScanning] = useState(false);
  const twoFactor = useStepUpCode(
    step.kind === "confirm" && step.device.two_factor,
  );

  const lookup = useMutation({
    mutationFn: (code: DeviceCode) => lookupDevice(code),
    onSuccess: (device, code) => {
      clear();
      // A typed code leaves the camera on, which would start again by itself
      // if the approval comes back to this step.
      setScanning(false);
      setStep({ kind: "confirm", code, device });
    },
    onError: fromError,
  });

  const approved = () => {
    clear();
    setStep({ kind: "done" });
  };
  const refused = (error: unknown) => {
    if (deviceCodeRefused(error)) setStep({ kind: "enter" });
    twoFactor.noteError(error);
    fromError(error);
  };
  const approve = useMutation({
    mutationFn: ({ code, proof }: { code: DeviceCode; proof: ApprovalProof }) =>
      approveDevice(code, proof),
    onSuccess: approved,
    onError: refused,
  });
  const passkey = useMutation({
    mutationFn: async (code: DeviceCode) => {
      const started = await startApprovalPasskey();
      const credential = await getPasskey(started.options);
      await approveDevice(code, {
        kind: "passkey",
        ceremony: started.ceremony,
        credential,
      });
    },
    onSuccess: approved,
    onError: (error) => {
      if (error instanceof PasskeyPromptError)
        setForm(t("approve.passkeyCancelled"));
      else refused(error);
    },
  });

  // Opened from a scanned QR code: its device shows at once.
  const { mutate: find } = lookup;
  useEffect(() => {
    if (linked) find(linked);
  }, [linked, find]);

  const close = () => {
    // The new device shows up once it picked up its session.
    if (step.kind === "done")
      void queryClient.invalidateQueries({ queryKey: sessionsKey(userId) });
    onClose();
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (step.kind === "enter") {
      if (lookup.isPending) return;
      const code = parseDeviceCode(typed);
      if (code) lookup.mutate(code);
      else setFields({ device_code: fieldMessage("device_code", "invalid") });
      return;
    }
    if (step.kind !== "confirm" || approve.isPending || passkey.isPending)
      return;
    if (twoFactor.missing) {
      setFields({ code: fieldMessage("code", "required") });
      return;
    }
    approve.mutate({
      code: step.code,
      proof:
        twoFactor.sent === undefined
          ? { kind: "none" }
          : { kind: "code", code: twoFactor.sent },
    });
  };

  if (step.kind === "done")
    return (
      <Modal open={open} onClose={close} title={t("approve.title")}>
        <div className="settings-form">
          <p role="status">{t("approve.done")}</p>
          <div className="settings-dialog-actions">
            <Button variant="primary" onClick={close}>
              {tc("done")}
            </Button>
          </div>
        </div>
      </Modal>
    );

  const scan = qrDetector() !== null;
  const passkeyOffered =
    step.kind === "confirm" &&
    step.device.two_factor &&
    step.device.passkey &&
    passkeysSupported();

  return (
    <Modal open={open} onClose={close} title={t("approve.title")}>
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        {step.kind === "enter" ? (
          <>
            <Field
              id="device_code"
              label={t("approve.code")}
              hint={t("approve.lead")}
              placeholder="ABCD-2345" // i18n-ok: a code's shape
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              autoFocus
              value={typed}
              onChange={(event) => {
                setTyped(event.target.value);
                clearField("device_code");
              }}
              error={errors.fields.device_code}
            />
            {scan && scanning ? (
              <QrScanner
                onCode={(code) => {
                  setScanning(false);
                  setTyped(formatDeviceCode(code));
                  clear();
                  lookup.mutate(code);
                }}
                onFailed={() => {
                  setScanning(false);
                  setForm(t("approve.cameraFailed"));
                }}
              />
            ) : null}
            {scan ? (
              <Button
                size="sm"
                className="self-start"
                icon={<CameraIcon size={16} />}
                onClick={() => setScanning((value) => !value)}
              >
                {scanning ? t("approve.scanStop") : t("approve.scan")}
              </Button>
            ) : null}
          </>
        ) : (
          <>
            <p className="approve-device__device">
              {t("approve.device", {
                device: deviceLabel(step.device),
                when: sinceWords(step.device.created_at),
              })}
            </p>
            <p className="approve-device__question">{t("approve.question")}</p>
            <p className="settings-row-note">{t("approve.warning")}</p>
            <StepUpCodeField
              code={twoFactor}
              error={errors.fields.code}
              onChange={() => clearField("code")}
            />
            {passkeyOffered ? (
              <Button
                size="sm"
                className="self-start"
                icon={<KeyIcon size={16} />}
                pending={passkey.isPending}
                pendingLabel={t("approve.passkeyWaiting")}
                disabled={approve.isPending}
                onClick={() => {
                  clear();
                  passkey.mutate(step.code);
                }}
              >
                {t("approve.passkey")}
              </Button>
            ) : null}
          </>
        )}
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          {step.kind === "enter" ? (
            <SubmitButton
              pending={lookup.isPending}
              pendingLabel={t("approve.lookingUp")}
              cooldown={cooldown}
            >
              {t("approve.lookup")}
            </SubmitButton>
          ) : (
            <SubmitButton
              pending={approve.isPending}
              pendingLabel={t("approve.submitting")}
              disabled={passkey.isPending}
              cooldown={cooldown}
            >
              {t("approve.submit")}
            </SubmitButton>
          )}
        </div>
      </form>
    </Modal>
  );
}

/** "gerade eben" within the first minute, then "vor 2 Minuten": a code
 * lives two minutes. */
function sinceWords(createdAt: string, now = serverNow()): string {
  const minutes = Math.floor((now - Date.parse(createdAt)) / 60_000);
  return minutes < 1 || Number.isNaN(minutes)
    ? translate(account, "devices.lastActive.now")
    : formatRelative(-minutes, "minute");
}

// ---------------------------------------------------------------------------
// Scanning: the browser's own QR reader on the camera's picture, where the
// browser has both. Everywhere else the code is typed.

type QrDetector = {
  detect(source: HTMLVideoElement): Promise<{ rawValue: string }[]>;
};
type QrDetectorClass = new (options: { formats: string[] }) => QrDetector;

/** `BarcodeDetector`, where there is a camera to feed it. */
function qrDetector(): QrDetectorClass | null {
  const detector = (globalThis as { BarcodeDetector?: QrDetectorClass })
    .BarcodeDetector;
  return typeof detector === "function" &&
    typeof globalThis.navigator?.mediaDevices?.getUserMedia === "function"
    ? detector
    : null;
}

/** How often the picture is searched for a QR code. */
const SCAN_MS = 250;

/** The camera's picture until it shows a QR code with a device's code. */
function QrScanner({
  onCode,
  onFailed,
}: {
  onCode: (code: DeviceCode) => void;
  onFailed: () => void;
}) {
  const t = useT(account);
  const video = useRef<HTMLVideoElement>(null);
  const found = useEffectEvent(onCode);
  const failed = useEffectEvent(onFailed);

  useEffect(() => {
    const Detector = qrDetector();
    const element = video.current;
    if (!Detector || !element) return;
    const controller = new AbortController();
    const { signal } = controller;
    let stream: MediaStream | null = null;
    const run = async () => {
      const detector = new Detector({ formats: ["qr_code"] });
      const media = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: "environment" },
        audio: false,
      });
      if (signal.aborted) {
        stopTracks(media);
        return;
      }
      stream = media;
      element.srcObject = media;
      await element.play();
      while (!signal.aborted) {
        const codes = await detector.detect(element);
        const code = codes
          .map((each) => scannedDeviceCode(each.rawValue))
          .find((each) => each !== null);
        if (code) {
          found(code);
          return;
        }
        await wait(SCAN_MS, signal);
      }
    };
    run().catch(() => {
      if (!signal.aborted) failed();
    });
    return () => {
      controller.abort();
      if (stream) stopTracks(stream);
    };
  }, []);

  return (
    <div className="approve-device__scanner">
      <video
        ref={video}
        className="approve-device__camera"
        aria-label={t("approve.camera")}
        muted
        playsInline
      />
      <p className="settings-hint">{t("approve.scanning")}</p>
    </div>
  );
}

function stopTracks(stream: MediaStream): void {
  for (const track of stream.getTracks()) track.stop();
}
