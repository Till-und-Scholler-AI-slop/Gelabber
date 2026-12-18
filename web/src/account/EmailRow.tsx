// Einstellungen → Sicherheit: the account's address, masked until
// "Anzeigen", and changing it (GEL-273).

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { useSessions } from "../auth/devices.ts";
import { useAccountMailStatus } from "../auth/mail.ts";
import { maskEmail } from "../auth/maskEmail.ts";
import { errorMessage, fieldMessage, validateNewEmail } from "../auth/rules.ts";
import { changeEmail, startOidc } from "../auth/session.ts";
import {
  CHANGE_EMAIL_RETURN,
  needsFreshSignIn,
  needsReauth,
  reopensEmailChange,
  signInMethodsKey,
  signInProvider,
  twoFactorOn,
  useSignInMethods,
} from "../auth/signInMethods.ts";
import { StepUpCodeField } from "../auth/StepUpCodeField.tsx";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useStepUpCode } from "../auth/useStepUpCode.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { T, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";

const strong = {
  b: (text: string) => <strong className="settings-strong">{text}</strong>,
};

/**
 * "Angemeldet als l•••@example.test" with "Anzeigen", masked again on every
 * visit, and "E-Mail ändern".
 */
export function EmailRow({ userId, email }: { userId: string; email: string }) {
  const t = useT(settings);
  const search = useSearch({ strict: false });
  const methods = useSignInMethods(userId).data;
  const sessions = useSessions(userId).data;
  const [shown, setShown] = useState(false);
  // Back from "Mit … bestätigen": the dialog is open again. The sign-in
  // section's feedback hook takes `change_email` out of the address.
  const [open, setOpen] = useState(() => reopensEmailChange(search));
  // Decided as the dialog opens, so it does not change while typing.
  const [confirmFirst, setConfirmFirst] = useState(false);
  return (
    <div className="settings-email">
      <p className="settings-hint">
        <T
          catalog={settings}
          k="security.signedInAs"
          params={{ email: shown ? email : maskEmail(email) }}
          tags={strong}
        />
      </p>
      <Button
        size="sm"
        variant="ghost"
        aria-pressed={shown}
        onClick={() => setShown(!shown)}
      >
        {shown ? t("security.email.hide") : t("security.email.show")}
      </Button>
      <Button
        size="sm"
        className="settings-email-change"
        onClick={() => {
          // Only an account without a password confirms with a sign-in.
          setConfirmFirst(
            methods?.password === false &&
              needsFreshSignIn(sessions, Date.now()),
          );
          setOpen(true);
        }}
      >
        {t("security.email.change")}
      </Button>
      <ChangeEmailDialog
        userId={userId}
        open={open}
        confirmFirst={confirmFirst}
        onClose={() => setOpen(false)}
      />
    </div>
  );
}

/**
 * Where the dialog is. Without account mail the address is shown in full
 * once more before it changes, since no mail would catch a typo.
 */
type Step =
  | { kind: "form" }
  | { kind: "check" }
  | { kind: "sent"; email: string }
  | { kind: "changed"; email: string };

/**
 * "E-Mail-Adresse ändern": the new address and the current password (none
 * for an account without one, which may need a fresh sign-in through its
 * provider instead), then a code while two-factor sign-in is on.
 */
export function ChangeEmailDialog({
  userId,
  open,
  onClose,
  confirmFirst = false,
  initialReauth = false,
}: {
  userId: string;
  open: boolean;
  onClose: () => void;
  /** The sign-in is too old: ask for a fresh one before the address. */
  confirmFirst?: boolean;
  /** Opens as after `reauth_required` (for tests and previews). */
  initialReauth?: boolean;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const queryClient = useQueryClient();
  const methods = useSignInMethods(userId).data;
  // Until the methods are known, ask for the password as most accounts have one.
  const hasPassword = methods?.password ?? true;
  const provider = methods ? signInProvider(methods) : null;
  const mail = useAccountMailStatus();
  const form = useRef<HTMLFormElement>(null);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [step, setStep] = useState<Step>({ kind: "form" });
  // The address the person already checked, so a code asked afterwards
  // does not show it a second time.
  const [checked, setChecked] = useState<string | null>(null);
  const [reauth, setReauth] = useState(initialReauth);
  const code = useStepUpCode(methods ? twoFactorOn(methods) : false);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const address = email.trim();
  const confirming = reauth || (confirmFirst && !hasPassword);

  const close = () => {
    setEmail("");
    setPassword("");
    setStep({ kind: "form" });
    setChecked(null);
    setReauth(false);
    code.reset();
    clear();
    onClose();
  };

  const mutation = useMutation({
    mutationFn: () =>
      changeEmail(address, hasPassword ? password : undefined, code.sent),
    onSuccess: (result) => {
      // A recovery code may have been used up.
      if (code.sent)
        void queryClient.invalidateQueries({
          queryKey: signInMethodsKey(userId),
        });
      setPassword("");
      code.reset();
      setStep(
        result.kind === "sent"
          ? { kind: "sent", email: address }
          : { kind: "changed", email: result.user.email },
      );
    },
    onError: (error) => {
      setStep({ kind: "form" });
      if (needsReauth(error)) {
        clear();
        setReauth(true);
        return;
      }
      code.noteError(error);
      fromError(error);
    },
  });

  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, { purpose: "sign_in", redirect: CHANGE_EMAIL_RETURN }),
    onError: fromError,
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirming || mutation.isPending) return;
    if (step.kind === "check") {
      setChecked(address);
      mutation.mutate();
      return;
    }
    const fields: Record<string, string> = {};
    const emailCode = validateNewEmail(address);
    if (emailCode) fields.email = fieldMessage("email", emailCode);
    if (hasPassword && password.length === 0)
      fields.current_password = fieldMessage("current_password", "required");
    if (code.missing) fields.code = fieldMessage("code", "required");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    if (mail !== true && checked !== address) {
      clear();
      setStep({ kind: "check" });
      return;
    }
    mutation.mutate();
  };

  const done = step.kind === "sent" || step.kind === "changed";
  return (
    <Modal
      open={open}
      onClose={close}
      title={t("security.email.title")}
      dirty={!done && (email !== "" || password !== "" || code.value !== "")}
    >
      {done ? (
        <div className="settings-form">
          <p role="status" className="settings-hint">
            <T
              catalog={settings}
              k={
                step.kind === "sent"
                  ? "security.email.sent"
                  : "security.email.changed"
              }
              params={{ email: step.email }}
              tags={strong}
            />
          </p>
          <div className="settings-dialog-actions">
            <Button initialFocus onClick={close}>
              {tc("close")}
            </Button>
          </div>
        </div>
      ) : (
        <form
          ref={form}
          onSubmit={onSubmit}
          noValidate
          className="settings-form"
        >
          {confirming ? (
            // The address waits until after the fresh sign-in: what was
            // typed here would be lost on the way to the provider.
            <div
              role={reauth ? "alert" : undefined}
              className="settings-row-note"
            >
              <p>
                {provider
                  ? t("security.email.reauthLead", { provider: provider.name })
                  : errorMessage("reauth_required")}
              </p>
              {provider ? (
                <Button
                  size="sm"
                  className="settings-signin-reauth"
                  initialFocus
                  pending={confirm.isPending}
                  pendingLabel={ta("oidc.redirecting", {
                    provider: provider.name,
                  })}
                  onClick={() => confirm.mutate(provider.id)}
                >
                  {t("security.signIn.reauth", { provider: provider.name })}
                </Button>
              ) : null}
            </div>
          ) : step.kind === "check" ? (
            <>
              <p className="settings-hint">{t("security.email.checkLead")}</p>
              <p className="settings-email-check">{address}</p>
            </>
          ) : (
            <>
              {mail === true ? (
                <p className="settings-hint">{t("security.email.leadMail")}</p>
              ) : null}
              <Field
                id="new_email"
                label={t("security.email.new")}
                type="email"
                autoComplete="email"
                inputMode="email"
                value={email}
                onChange={(event) => {
                  setEmail(event.target.value);
                  clearField("email");
                }}
                error={errors.fields.email}
              />
              {hasPassword ? (
                <PasswordField
                  id="email_current_password"
                  label={t("security.currentPassword")}
                  autoComplete="current-password"
                  value={password}
                  onChange={(event) => {
                    setPassword(event.target.value);
                    clearField("current_password");
                  }}
                  error={errors.fields.current_password}
                />
              ) : null}
              <StepUpCodeField
                code={code}
                error={errors.fields.code}
                onChange={() => clearField("code")}
              />
            </>
          )}
          <FormError message={errors.form} reference={errors.reference} />
          <div className="settings-dialog-actions">
            {step.kind === "check" ? (
              <GhostButton onClick={() => setStep({ kind: "form" })}>
                {tc("back")}
              </GhostButton>
            ) : (
              <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
            )}
            {confirming ? null : (
              <SubmitButton
                pending={mutation.isPending}
                cooldown={cooldown}
                pendingLabel={
                  mail === true ? ta("page.sending") : t("security.changing")
                }
              >
                {mail === true
                  ? t("security.email.sendLink")
                  : step.kind === "check" || checked === address
                    ? t("security.email.submit")
                    : tc("next")}
              </SubmitButton>
            )}
          </div>
        </form>
      )}
    </Modal>
  );
}
