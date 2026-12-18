import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { ApiError, type ApiErrorCode } from "../api/client.ts";
import { afterSignIn } from "../auth/codeStep.ts";
import { confirmationHelpReason } from "../auth/confirmationHelp.ts";
import { approvesDevice } from "../auth/deviceSignIn.ts";
import { useAccountMailStatus } from "../auth/mail.ts";
import { isInviteRedirect, savePendingRedirect } from "../auth/redirect.ts";
import { deactivationOf, type Deactivation } from "../auth/restore.ts";
import {
  fieldMessage,
  oidcErrorMessage,
  passkeySignInFailure,
  validateEmail,
} from "../auth/rules.ts";
import { usePasskeySignIn } from "../auth/providers.ts";
import {
  login,
  signInWithPasskey,
  startOidc,
  type SessionEndReason,
} from "../auth/session.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { SignedInAccounts } from "../components/AccountSwitcher.tsx";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { disabledMeasure, type Measure } from "../components/measure.ts";
import { MeasureDetails } from "../components/MeasureDetails.tsx";
import { ProviderSignIn } from "../components/ProviderButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { KeyIcon, QrCodeIcon } from "../components/Icons.tsx";
import { formatDate } from "../i18n/format.ts";
import { DesktopAppDisclosure } from "../pwa/DesktopApp.tsx";
import { InstallDisclosure } from "../pwa/InstallApp.tsx";
import { installHintUseful, useInstallation } from "../pwa/install.ts";
import { InviteContextBanner } from "./AuthLayout.tsx";
import { ConfirmationHelp } from "./ConfirmationHelp.tsx";
import { DeviceSignInPanel } from "./DeviceSignInPanel.tsx";
import { RestoreAccountDialog } from "./RestoreAccountDialog.tsx";

/** The banner for each way a session ends (GEL-83). */
const REASON_TEXT = {
  expired: "login.sessionExpired",
  signed_out: "login.signedOut",
  password_changed: "login.passwordChanged",
  disabled: "login.accountDisabled",
  deleted: "login.accountDeleted",
  deactivated: "notice.deactivated",
} as const satisfies Record<SessionEndReason, string>;

/**
 * A sign-in the API refused because its owner deactivated the account
 * (GEL-287) or deleted it, the deletion still waiting (GEL-291), kept while
 * the page asks whether to restore it: the password sign-in as it was sent,
 * the provider whose sign-in came back with
 * `oidc_error=account_deactivated`, or a passkey, which is asked again.
 */
type RefusedSignIn = (
  | ({ kind: "password" } & PasswordSignIn)
  | { kind: "provider"; provider: string }
  | { kind: "passkey" }
) &
  Deactivation;

type PasswordSignIn = { email: string; password: string };

export function LoginPage() {
  const t = useT(auth);
  const navigate = useNavigate();
  const {
    redirect,
    reason,
    email: carriedEmail,
    oidc_error: oidcError,
    provider: refusedProvider,
    until,
  } = useSearch({ from: "/auth/login" });
  // A provider that refused an unconfirmed account names its address.
  const [email, setEmail] = useState(carriedEmail ?? "");
  const [password, setPassword] = useState("");
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, setForm, fromError, cooldown } =
    useFormErrors(form);
  const passkeyOffered = usePasskeySignIn();
  // "Mit anderem Gerät anmelden" (GEL-266) shows its code instead of the form.
  const [withDevice, setWithDevice] = useState(false);
  const installHint = useInstallation(installHintUseful);
  const accountMail = useAccountMailStatus();
  const invited = isInviteRedirect(redirect);
  // Why this page's last sign-in was refused, for the confirmation help.
  const [refusal, setRefusal] = useState<ApiErrorCode | null>(null);
  // Why, until when and whom to ask, when it was a disabled account.
  const [disabled, setDisabled] = useState<Measure | null>(null);
  const help = confirmationHelpReason(refusal, oidcError, accountMail);
  const [deactivated, setDeactivated] = useState<RefusedSignIn | null>(() =>
    oidcError === "account_deactivated" && refusedProvider
      ? { kind: "provider", provider: refusedProvider, until: until ?? null }
      : null,
  );

  const mutation = useMutation({
    mutationFn: (sent: PasswordSignIn & { restore?: boolean }) =>
      login(sent.email, sent.password, { restore: sent.restore }),
    onSuccess: (signedIn) => {
      // The session store already holds the user, unless a code is asked
      // first; this is a client-side route change, nothing reloads.
      void navigate({ href: afterSignIn(signedIn, redirect), replace: true });
    },
    onError: (error, sent) => {
      const deactivation = deactivationOf(error);
      if (deactivation) {
        setDeactivated({
          kind: "password",
          email: sent.email,
          password: sent.password,
          ...deactivation,
        });
        return;
      }
      setDeactivated(null);
      // A fresh confirmation link is on its way; it opens in a new tab,
      // which only knows where to continue from here.
      if (
        redirect &&
        error instanceof ApiError &&
        error.code === "email_unverified"
      )
        savePendingRedirect(redirect);
      setRefusal(error instanceof ApiError ? error.code : "internal");
      setDisabled(disabledMeasure(error));
      fromError(error);
    },
  });

  // Nothing typed: the passkey names the account and counts as both
  // factors, so it never leads to the code step (GEL-262).
  const passkey = useMutation({
    mutationFn: ({ restore }: { restore: boolean }) =>
      signInWithPasskey(undefined, { restore }),
    onSuccess: () => void navigate({ href: redirect ?? "/", replace: true }),
    onError: (error) => {
      const deactivation = deactivationOf(error);
      if (deactivation) {
        setDeactivated({ kind: "passkey", ...deactivation });
        return;
      }
      setDeactivated(null);
      setRefusal(error instanceof ApiError ? error.code : null);
      setDisabled(disabledMeasure(error));
      const cancelled = passkeySignInFailure(error);
      if (cancelled) setForm(cancelled);
      else fromError(error);
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setRefusal(null);
    setDisabled(null);
    const fields: Record<string, string> = {};
    const emailCode = validateEmail(email);
    if (emailCode) fields.email = fieldMessage("email", emailCode);
    if (password.length === 0)
      fields.password = fieldMessage("password", "required");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    mutation.mutate({ email, password });
  };

  // The provider's flow starts over and comes back signed in.
  const restart = useMutation({
    mutationFn: (provider: string) =>
      startOidc(provider, { purpose: "sign_in", redirect, restore: true }),
    onError: (error) => {
      setDeactivated(null);
      fromError(error);
    },
  });

  const restore = (refused: RefusedSignIn) => {
    if (refused.kind === "provider") restart.mutate(refused.provider);
    else if (refused.kind === "passkey") passkey.mutate({ restore: true });
    else
      mutation.mutate({
        email: refused.email,
        password: refused.password,
        restore: true,
      });
  };

  const typedEmail = email.trim();

  if (withDevice)
    return (
      <section className="lr-auth-card">
        <DeviceSignInPanel
          // Approved: this tab holds the session already, as after a
          // password, and any account waiting here stays (GEL-281).
          onSignedIn={() =>
            void navigate({ href: redirect ?? "/", replace: true })
          }
          onClose={() => setWithDevice(false)}
        />
      </section>
    );

  return (
    <section className="lr-auth-card">
      {invited ? <InviteContextBanner /> : null}
      {reason ? (
        <p role="status" className="auth-banner">
          {reason === "deleted" && until
            ? t("notice.deletionScheduled", { date: formatDate(until) })
            : t(REASON_TEXT[reason])}
        </p>
      ) : null}
      {approvesDevice(redirect) ? (
        <p role="status" className="auth-banner">
          {t("login.approveDevice")}
        </p>
      ) : null}
      <h1>{t("login.title")}</h1>
      <SignedInAccounts redirect={redirect} />
      {invited ? (
        <>
          <p className="auth-lead">{t("login.newHere")}</p>
          <Link
            to="/register"
            search={{ redirect }}
            className={buttonClass({ size: "lg", className: "mt-3" })}
          >
            {t("login.createAccount")}
          </Link>
        </>
      ) : (
        <p className="auth-lead">
          {t("login.noAccount")}{" "}
          <Link
            to="/register"
            search={redirect ? { redirect } : {}}
            className="auth-link"
          >
            {t("login.register")}
          </Link>
        </p>
      )}
      <ProviderSignIn
        action="sign_in"
        redirect={redirect}
        onError={fromError}
        passkey={
          passkeyOffered ? (
            <Button
              size="lg"
              className="auth-provider"
              icon={<KeyIcon size={20} />}
              pending={passkey.isPending}
              pendingLabel={t("passkey.waiting")}
              onClick={() => {
                setRefusal(null);
                setDisabled(null);
                passkey.mutate({ restore: false });
              }}
            >
              {t("passkey.signIn")}
            </Button>
          ) : null
        }
      />

      <form ref={form} onSubmit={onSubmit} noValidate className="auth-form">
        <Field
          id="email"
          label={t("fieldLabel.email")}
          type="email"
          autoComplete="email"
          inputMode="email"
          autoFocus
          value={email}
          onChange={(event) => {
            setEmail(event.target.value);
            clearField("email");
          }}
          error={errors.fields.email}
        />
        <PasswordField
          id="password"
          label={t("fieldLabel.password")}
          autoComplete="current-password"
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            clearField("password");
          }}
          error={errors.fields.password}
        />
        {errors.form === null && oidcError ? (
          // Why the provider sign-in came back here; nothing failed on
          // this page, so no alert.
          <p role="status" className="ui-form-error">
            {help === "provider"
              ? t("login.oidcAccountUnverified")
              : oidcErrorMessage(oidcError)}
          </p>
        ) : (
          <FormError message={errors.form} reference={errors.reference} />
        )}
        {errors.form !== null && disabled ? (
          <MeasureDetails measure={disabled} review />
        ) : null}
        {help ? (
          <ConfirmationHelp
            // A new reason starts over, so a sign-in refused after the
            // provider's help gets its cooldown for the link it just sent.
            key={help}
            reason={help}
            email={email}
            onInvalidEmail={(code) =>
              setFields({ email: fieldMessage("email", code) })
            }
          />
        ) : null}
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("login.submitting")}
          cooldown={cooldown}
        >
          {t("login.submit")}
        </SubmitButton>
        <p className="auth-recovery">
          {accountMail === true ? (
            <Link
              to="/forgot-password"
              search={typedEmail ? { email: typedEmail } : {}}
              className="auth-link"
            >
              {t("page.forgotPassword")}
            </Link>
          ) : accountMail === false ? (
            t("login.forgotPasswordNoMail")
          ) : null}
        </p>
      </form>
      <Button
        size="lg"
        className="auth-device-sign-in"
        icon={<QrCodeIcon size={20} />}
        onClick={() => setWithDevice(true)}
      >
        {t("deviceSignIn.open")}
      </Button>
      {installHint && <InstallDisclosure />}
      <DesktopAppDisclosure />
      <RestoreAccountDialog
        refused={deactivated}
        pending={mutation.isPending || restart.isPending || passkey.isPending}
        onRestore={restore}
        onCancel={() => setDeactivated(null)}
      />
    </section>
  );
}
