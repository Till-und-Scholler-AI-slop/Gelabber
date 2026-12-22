// Einstellungen → Sicherheit → Anmeldung: the row "Authenticator-App"
// (GEL-258). It sets two-factor sign-in up, makes new recovery codes and
// turns it off again.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState, type FormEvent, type ReactNode } from "react";

import { errorMessage, fieldMessage } from "../auth/rules.ts";
import { useSessions } from "../auth/devices.ts";
import {
  confirmAuthenticator,
  newRecoveryCodes,
  setUpAuthenticator,
  startOidc,
  turnOffAuthenticator,
  useSession,
} from "../auth/session.ts";
import {
  needsFreshSignIn,
  needsReauth,
  SET_UP_AUTHENTICATOR_RETURN,
  signInMethodsKey,
  signInProvider,
} from "../auth/signInMethods.ts";
import type {
  AuthenticatorSetup,
  AuthProvider,
  SignInMethods,
} from "../auth/types.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { CodeField } from "../components/CodeField.tsx";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { QrCode } from "../components/QrCode.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatDate } from "../i18n/format.ts";
import { copyText } from "../servers/clipboard.ts";

/** The methods refetched: the date, and how many recovery codes are left. */
function useRefreshMethods(userId: string): () => void {
  const queryClient = useQueryClient();
  return () =>
    void queryClient.invalidateQueries({ queryKey: signInMethodsKey(userId) });
}

/**
 * The row: nothing while the server offers no two-factor sign-in and the
 * account has none. The dialogs stay mounted across turning it on and off,
 * so setting up can end on the recovery codes.
 */
export function TwoFactorRow({
  userId,
  methods,
  reopen = false,
}: {
  userId: string;
  methods: SignInMethods;
  /** Back from the fresh sign-in Einrichten asked for: open it again. */
  reopen?: boolean;
}) {
  const t = useT(settings);
  const queryClient = useQueryClient();
  const refresh = useRefreshMethods(userId);
  const sessions = useSessions(userId).data;
  const { status, show } = useInlineStatus();
  const twoFactor = methods.two_factor;
  const [dialog, setDialog] = useState<"setUp" | "newCodes" | "turnOff" | null>(
    () => (reopen && twoFactor.since === null ? "setUp" : null),
  );
  // Decided as the dialog opens, so it does not change while it is open.
  const [confirmFirst, setConfirmFirst] = useState(false);
  if (!twoFactor.available && twoFactor.since === null) return null;
  const close = () => setDialog(null);
  const open = (next: typeof dialog) => {
    show(null);
    setConfirmFirst(
      !methods.password && needsFreshSignIn(sessions, Date.now()),
    );
    setDialog(next);
  };
  return (
    <ActionRow
      section="two-factor"
      title={t("security.twoFactor")}
      hint={
        twoFactor.since === null
          ? t("security.twoFactor.off")
          : t("security.twoFactor.on", {
              date: formatDate(twoFactor.since),
              count: twoFactor.recovery_codes_left,
            })
      }
      status={status}
      action={(describedBy) =>
        twoFactor.since === null ? (
          <Button
            size="sm"
            aria-describedby={describedBy}
            onClick={() => open("setUp")}
          >
            {t("security.twoFactor.setUp")}
          </Button>
        ) : (
          <div className="settings-action-row__buttons">
            <Button
              size="sm"
              aria-describedby={describedBy}
              onClick={() => open("newCodes")}
            >
              {t("security.twoFactor.newCodes")}
            </Button>
            <Button
              size="sm"
              aria-describedby={describedBy}
              onClick={() => open("turnOff")}
            >
              {t("security.twoFactor.turnOff")}
            </Button>
          </div>
        )
      }
    >
      <SetUpDialog
        open={dialog === "setUp"}
        hasPassword={methods.password}
        provider={signInProvider(methods)}
        confirmFirst={confirmFirst}
        onClose={close}
        onTurnedOn={refresh}
      />
      <NewCodesDialog
        open={dialog === "newCodes"}
        onClose={close}
        onCreated={refresh}
      />
      <TurnOffDialog
        open={dialog === "turnOff"}
        onClose={close}
        onTurnedOff={(next) => {
          queryClient.setQueryData(signInMethodsKey(userId), next);
          show({ tone: "success", message: t("security.twoFactor.turnedOff") });
        }}
      />
    </ActionRow>
  );
}

type SetUpDialogProps = {
  open: boolean;
  hasPassword: boolean;
  provider: AuthProvider | null;
  /** The sign-in of an account without a password is too old: ask for a
   * fresh one first. */
  confirmFirst?: boolean;
  onClose: () => void;
  onTurnedOn: () => void;
};

/**
 * "Einrichten" in three steps: the password (a stolen session must not lock
 * the owner out), the QR code with a first code of the app, the recovery
 * codes.
 */
export function SetUpDialog({
  open,
  hasPassword,
  provider,
  confirmFirst = false,
  onClose,
  onTurnedOn,
}: SetUpDialogProps) {
  const t = useT(settings);
  const [key, setKey] = useState<AuthenticatorSetup | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);
  const [touched, setTouched] = useState(false);
  const [saved, setSaved] = useState(false);
  const close = () => {
    setKey(null);
    setCodes(null);
    setTouched(false);
    setSaved(false);
    onClose();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={
        codes
          ? t("security.twoFactor.codes.title")
          : t("security.twoFactor.setUp.title")
      }
      dirty={codes ? !saved : key !== null || touched}
    >
      {codes ? (
        <RecoveryCodes
          codes={codes}
          onSaved={() => setSaved(true)}
          onDone={close}
        />
      ) : key ? (
        <ScanStep
          setup={key}
          onCancel={close}
          onConfirmed={(created) => {
            setCodes(created);
            onTurnedOn();
          }}
        />
      ) : (
        <ConfirmStep
          hasPassword={hasPassword}
          provider={provider}
          confirmFirst={confirmFirst}
          onTouched={setTouched}
          onCancel={close}
          onReady={setKey}
        />
      )}
    </Modal>
  );
}

/** Step 1: the password, or for an account without one a recent sign-in. */
function ConfirmStep({
  hasPassword,
  provider,
  confirmFirst,
  onTouched,
  onCancel,
  onReady,
}: {
  hasPassword: boolean;
  provider: AuthProvider | null;
  confirmFirst: boolean;
  onTouched: (touched: boolean) => void;
  onCancel: () => void;
  onReady: (setup: AuthenticatorSetup) => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const form = useRef<HTMLFormElement>(null);
  const [password, setPassword] = useState("");
  const [reauth, setReauth] = useState(false);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const confirming = !hasPassword && (confirmFirst || reauth);

  const setUp = useMutation({
    mutationFn: () => setUpAuthenticator(hasPassword ? password : undefined),
    onSuccess: onReady,
    onError: (error) => {
      if (needsReauth(error)) {
        clear();
        setReauth(true);
      } else fromError(error);
    },
  });
  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, {
        purpose: "sign_in",
        redirect: SET_UP_AUTHENTICATOR_RETURN,
      }),
    onError: fromError,
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirming || setUp.isPending) return;
    if (hasPassword && password === "") {
      setFields({
        current_password: fieldMessage("current_password", "required"),
      });
      return;
    }
    setUp.mutate();
  };

  return (
    <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
      <p className="settings-hint">{t("security.twoFactor.setUp.lead")}</p>
      {confirming ? (
        <div role={reauth ? "alert" : undefined} className="settings-row-note">
          <p>
            {provider
              ? t("security.twoFactor.setUp.reauthLead", {
                  provider: provider.name,
                })
              : errorMessage("reauth_required")}
          </p>
          {provider ? (
            <Button
              size="sm"
              className="settings-signin-reauth"
              initialFocus
              pending={confirm.isPending}
              pendingLabel={ta("oidc.redirecting", { provider: provider.name })}
              onClick={() => confirm.mutate(provider.id)}
            >
              {t("security.signIn.reauth", { provider: provider.name })}
            </Button>
          ) : null}
        </div>
      ) : hasPassword ? (
        <PasswordField
          id="authenticator_current_password"
          label={t("security.currentPassword")}
          autoComplete="current-password"
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            onTouched(event.target.value !== "");
            clearField("current_password");
          }}
          error={errors.fields.current_password}
        />
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-dialog-actions">
        <GhostButton onClick={onCancel}>{tc("cancel")}</GhostButton>
        {confirming ? null : (
          <SubmitButton
            pending={setUp.isPending}
            pendingLabel={t("security.twoFactor.setUp.loading")}
            cooldown={cooldown}
          >
            {t("security.twoFactor.setUp.next")}
          </SubmitButton>
        )}
      </div>
    </form>
  );
}

/** The key in groups of four, easier to type into the app. */
function groups(secret: string): string {
  return secret.replace(/(.{4})(?=.)/g, "$1 ");
}

/** Step 2: the app scans the QR code and answers with its first code. */
export function ScanStep({
  setup,
  onCancel,
  onConfirmed,
}: {
  setup: AuthenticatorSetup;
  onCancel: () => void;
  onConfirmed: (recoveryCodes: string[]) => void;
}) {
  const t = useT(settings);
  // Not the code field: a phone's keyboard would cover the QR code.
  const lead = useFocusOnMount<HTMLParagraphElement>();
  return (
    <CodeForm
      label={t("security.twoFactor.setUp.code")}
      digits
      submitLabel={t("security.twoFactor.setUp.submit")}
      pendingLabel={t("security.twoFactor.setUp.submitting")}
      send={confirmAuthenticator}
      onDone={onConfirmed}
      onCancel={onCancel}
    >
      <p ref={lead} tabIndex={-1} className="settings-hint">
        {t("security.twoFactor.setUp.scan")}
      </p>
      <QrCode text={setup.uri} label={t("security.twoFactor.setUp.qr")} />
      <div className="two-factor-key">
        <span className="settings-hint">
          {t("security.twoFactor.setUp.secret")}
        </span>
        <code>{groups(setup.secret)}</code>
        <CopyButton size="sm" onCopy={() => copyText(setup.secret)}>
          {t("security.twoFactor.setUp.copySecret")}
        </CopyButton>
      </div>
    </CodeForm>
  );
}

/** Step 3, and the end of "Neue Codes": the codes, shown only now. */
export function RecoveryCodes({
  codes,
  onSaved,
  onDone,
}: {
  codes: string[];
  onSaved: () => void;
  onDone: () => void;
}) {
  const t = useT(settings);
  const leadId = useId();
  // The form that had the focus is gone: what matters now is this list.
  const list = useFocusOnMount<HTMLOListElement>();
  const email = useSession((state) => state.user?.email ?? "");
  return (
    <div className="settings-form">
      <p id={leadId} className="settings-hint">
        {t("security.twoFactor.codes.lead")}
      </p>
      <ol
        ref={list}
        tabIndex={-1}
        aria-describedby={leadId}
        aria-label={t("security.twoFactor.codes.title")}
        className="recovery-codes"
      >
        {codes.map((code) => (
          <li key={code}>
            <code>{code}</code>
          </li>
        ))}
      </ol>
      <div className="settings-actions">
        <Button
          size="sm"
          onClick={() => {
            downloadCodes(codes, email);
            onSaved();
          }}
        >
          {t("security.twoFactor.codes.download")}
        </Button>
        <CopyButton
          size="sm"
          onCopy={async () => {
            const copied = await copyText(codes.join("\n"));
            if (copied) onSaved();
            return copied;
          }}
        >
          {t("security.twoFactor.codes.copy")}
        </CopyButton>
      </div>
      <div className="settings-dialog-actions">
        <Button variant="primary" onClick={onDone}>
          {t("security.twoFactor.codes.done")}
        </Button>
      </div>
    </div>
  );
}

function downloadCodes(codes: string[], email: string): void {
  const title = translate(settings, "security.twoFactor.codes.fileTitle", {
    email,
  });
  const url = URL.createObjectURL(
    new Blob([`${title}\n\n${codes.join("\n")}\n`], { type: "text/plain" }),
  );
  const link = document.createElement("a");
  link.href = url;
  link.download = `${translate(settings, "security.twoFactor.codes.fileName")}.txt`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** "Neue Codes": a code, then the ten new recovery codes. */
export function NewCodesDialog({
  open,
  onClose,
  onCreated,
}: {
  open: boolean;
  onClose: () => void;
  onCreated: () => void;
}) {
  const t = useT(settings);
  const [codes, setCodes] = useState<string[] | null>(null);
  const [saved, setSaved] = useState(false);
  const close = () => {
    setCodes(null);
    setSaved(false);
    onClose();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={
        codes
          ? t("security.twoFactor.codes.title")
          : t("security.twoFactor.newCodes.title")
      }
      dirty={codes !== null && !saved}
    >
      {codes ? (
        <RecoveryCodes
          codes={codes}
          onSaved={() => setSaved(true)}
          onDone={close}
        />
      ) : (
        <CodeForm
          label={t("security.twoFactor.code")}
          hint={t("security.twoFactor.codeHint")}
          submitLabel={t("security.twoFactor.newCodes.submit")}
          pendingLabel={t("security.twoFactor.newCodes.submitting")}
          send={newRecoveryCodes}
          onDone={(created) => {
            setCodes(created);
            onCreated();
          }}
          onCancel={close}
        >
          <p className="settings-hint">
            {t("security.twoFactor.newCodes.lead")}
          </p>
        </CodeForm>
      )}
    </Modal>
  );
}

/** "Abschalten", with a code. */
export function TurnOffDialog({
  open,
  onClose,
  onTurnedOff,
}: {
  open: boolean;
  onClose: () => void;
  onTurnedOff: (methods: SignInMethods) => void;
}) {
  const t = useT(settings);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("security.twoFactor.turnOff.title")}
    >
      <CodeForm
        label={t("security.twoFactor.code")}
        hint={t("security.twoFactor.codeHint")}
        submitLabel={t("security.twoFactor.turnOff")}
        pendingLabel={t("security.twoFactor.turnOff.submitting")}
        send={turnOffAuthenticator}
        onDone={(methods) => {
          onClose();
          onTurnedOff(methods);
        }}
        onCancel={onClose}
      >
        <p className="settings-hint">{t("security.twoFactor.turnOff.lead")}</p>
      </CodeForm>
    </Modal>
  );
}

/** A dialog's form with the code as its one field, under `children`. */
function CodeForm<T>({
  label,
  hint,
  digits,
  submitLabel,
  pendingLabel,
  send,
  onDone,
  onCancel,
  children,
}: {
  label: string;
  hint?: string;
  /** Takes the app's code only, and leaves the focus to `children`. */
  digits?: boolean;
  submitLabel: string;
  pendingLabel: string;
  send: (code: string) => Promise<T>;
  onDone: (answer: T) => void;
  onCancel: () => void;
  children: ReactNode;
}) {
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [code, setCode] = useState("");
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const mutation = useMutation({
    mutationFn: () => send(code.trim()),
    onSuccess: onDone,
    onError: fromError,
  });
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (mutation.isPending) return;
    if (code.trim() === "") {
      setFields({ code: fieldMessage("code", "required") });
      return;
    }
    mutation.mutate();
  };
  return (
    <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
      {children}
      <CodeField
        id="authenticator_code"
        label={label}
        hint={hint}
        digits={digits}
        autoFocus={!digits}
        value={code}
        onChange={(value) => {
          setCode(value);
          clearField("code");
        }}
        error={errors.fields.code}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-dialog-actions">
        <GhostButton onClick={onCancel}>{tc("cancel")}</GhostButton>
        <SubmitButton
          pending={mutation.isPending}
          pendingLabel={pendingLabel}
          cooldown={cooldown}
        >
          {submitLabel}
        </SubmitButton>
      </div>
    </form>
  );
}
