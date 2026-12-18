import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type FormEvent,
} from "react";

import { ApiError } from "../api/client.ts";
import { afterSignIn } from "../auth/codeStep.ts";
import {
  isInviteRedirect,
  savePendingRedirect,
  takePendingRedirect,
} from "../auth/redirect.ts";
import {
  PASSWORD_MIN,
  apiErrorMessage,
  errorMessage,
  fieldMessage,
  oidcErrorMessage,
  validateName,
  validateNewEmail,
  validatePassword,
} from "../auth/rules.ts";
import {
  admissionCodes,
  isAdmissionError,
  showsInvitationField,
  showsInvitationOnly,
  useRegistrationMode,
  validateInvitation,
  withoutInvitationField,
} from "../auth/registration.ts";
import { consentBody, validateAge } from "../auth/consent.ts";
import { login, register } from "../auth/session.ts";
import type { SignInResult } from "../auth/types.ts";
import { RESEND_COOLDOWN_S, useCooldown } from "../auth/useCooldown.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useRegistrationConsent } from "../auth/useRegistrationConsent.ts";
import { normaliseUsername, validateUsername } from "../auth/username.ts";
import { useSuggestedUsername } from "../auth/useSuggestedUsername.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { ProviderSignIn } from "../components/ProviderButton.tsx";
import { RegistrationConsent } from "../components/RegistrationConsent.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { UsernameField } from "../components/UsernameField.tsx";
import { T, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { InviteContextBanner } from "./AuthLayout.tsx";

export function RegisterPage() {
  const t = useT(auth);
  const navigate = useNavigate();
  const {
    redirect,
    invitation: invitationParam,
    oidc_error: oidcError,
  } = useSearch({ from: "/auth/register" });
  const { name, setName, username, setUsername } = useSuggestedUsername();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [invitation, setInvitation] = useState(invitationParam ?? "");
  const mode = useRegistrationMode();
  const { consent, setAgeConfirmed, refused } = useRegistrationConsent();
  // A refusal for want of a code brings the field up even before (or
  // without) the mode check.
  const [asked, setAsked] = useState(
    oidcError === "invitation_required" || oidcError === "invitation_invalid",
  );
  const codeState = { mode, invitation: invitationParam, redirect, asked };
  const askCode = showsInvitationField(codeState);
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const [mailedTo, setMailedTo] = useState<string | null>(null);
  const invited = isInviteRedirect(redirect);

  const mutation = useMutation({
    mutationFn: () =>
      register(
        email,
        password,
        name,
        normaliseUsername(username),
        admissionCodes(askCode ? invitation : null, redirect),
        consentBody(consent),
      ),
    onSuccess: (user) => {
      // `null`: the server mailed a confirmation link and nobody is signed in.
      if (user === null) {
        // The link opens in a new tab, which only knows the target from here.
        if (redirect) savePendingRedirect(redirect);
        setMailedTo(email.trim());
        return;
      }
      void navigate({ href: redirect ?? "/", replace: true });
    },
    onError: (error) => {
      refused(error);
      if (!isAdmissionError(error)) {
        fromError(error);
      } else if (showsInvitationField({ ...codeState, asked: true })) {
        setAsked(true);
        fromError(error);
      } else {
        // A server invite was followed: no field to point at.
        fromError(withoutInvitationField(error));
      }
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const fields: Record<string, string> = {};
    const checks = [
      ["name", validateName(name)],
      ["username", validateUsername(username)],
      ["email", validateNewEmail(email)],
      ["password", validatePassword(password)],
      [
        "invitation",
        askCode ? validateInvitation(invitation, mode, redirect) : null,
      ],
      ["age_confirmed", validateAge(consent)],
    ] as const;
    for (const [field, code] of checks) {
      if (code) fields[field] = fieldMessage(field, code);
    }
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    mutation.mutate();
  };

  if (mailedTo !== null) {
    return (
      <MailSent
        email={mailedTo}
        password={password}
        redirect={redirect}
        onOtherAddress={() => {
          setMailedTo(null);
          // The form mounts again; its address field is the one to fix.
          requestAnimationFrame(() =>
            form.current?.querySelector<HTMLInputElement>("#email")?.focus(),
          );
        }}
      />
    );
  }

  return (
    <section className="lr-auth-card">
      {invited ? <InviteContextBanner /> : null}
      {/* A refused provider sign-in says why at the form, as on /login. */}
      {!oidcError && showsInvitationOnly(codeState) ? (
        <p role="status" className="auth-banner">
          {t("register.invitationOnly")}
        </p>
      ) : null}
      <h1>{t("register.title")}</h1>
      <p className="auth-lead">
        {t("register.haveAccount")}{" "}
        <Link
          to="/login"
          search={redirect ? { redirect } : {}}
          className="auth-link"
        >
          {t("register.signIn")}
        </Link>
      </p>
      <ProviderSignIn
        action="sign_up"
        redirect={redirect}
        // A new account on an invitation-only instance needs the code too.
        invitation={() =>
          admissionCodes(askCode ? invitation : null, undefined).invitation
        }
        onError={fromError}
      />

      <form ref={form} onSubmit={onSubmit} noValidate className="auth-form">
        <Field
          id="name"
          label={t("fieldLabel.name")}
          type="text"
          autoComplete="nickname"
          autoFocus
          maxLength={64}
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            clearField("name");
          }}
          error={errors.fields.name}
          hint={t("register.nameHint")}
        />
        <UsernameField
          value={username}
          onChange={(value) => {
            setUsername(value);
            clearField("username");
          }}
          error={errors.fields.username}
          hint={t("register.usernameHint")}
        />
        <Field
          id="email"
          label={t("fieldLabel.email")}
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
        <PasswordField
          id="password"
          label={t("fieldLabel.password")}
          autoComplete="new-password"
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            clearField("password");
          }}
          error={errors.fields.password}
          hint={t("page.passwordHint", { min: PASSWORD_MIN })}
        />
        {askCode ? (
          <Field
            id="invitation"
            label={t("fieldLabel.invitation")}
            type="text"
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            maxLength={64}
            value={invitation}
            onChange={(event) => {
              setInvitation(event.target.value);
              clearField("invitation");
            }}
            error={errors.fields.invitation}
          />
        ) : null}
        <RegistrationConsent
          consent={consent}
          onAgeConfirmed={(confirmed) => {
            setAgeConfirmed(confirmed);
            clearField("age_confirmed");
          }}
          error={errors.fields.age_confirmed}
        />
        {errors.form === null && oidcError ? (
          // Why the provider sign-in came back here; nothing failed on
          // this page, so no alert.
          <p role="status" className="ui-form-error">
            {oidcErrorMessage(oidcError)}
          </p>
        ) : (
          <FormError message={errors.form} reference={errors.reference} />
        )}
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("register.submitting")}
          cooldown={cooldown}
        >
          {t("register.submit")}
        </SubmitButton>
      </form>
    </section>
  );
}

/** The least time between two checks that the window's focus starts. */
export const CONFIRMATION_CHECK_MS = 10_000;

/**
 * "Postfach prüfen": what happens next, a resend that does not need a
 * detour through the sign-in page, and a way back to fix the address.
 * Once the address is confirmed (in another tab or on another device),
 * coming back to this window or "Ich habe bestätigt" signs in with the
 * password from the form, without sending another mail.
 */
export function MailSent({
  email,
  password,
  redirect,
  onOtherAddress,
}: {
  email: string;
  password: string;
  redirect: string | undefined;
  onOtherAddress: () => void;
}) {
  const t = useT(auth);
  const navigate = useNavigate();
  const heading = useFocusOnMount<HTMLHeadingElement>();
  // The first mail just went out.
  const { seconds, start } = useCooldown(RESEND_COOLDOWN_S);
  const { status, show } = useInlineStatus();
  const lastCheck = useRef(-Infinity);

  const signedIn = (result: SignInResult) => {
    // Confirmed meanwhile: signed in now, and the parked target is not
    // needed any more.
    takePendingRedirect();
    void navigate({ href: afterSignIn(result, redirect), replace: true });
  };
  const showError = (error: unknown) =>
    show({
      tone: "error",
      message:
        error instanceof ApiError
          ? apiErrorMessage(error)
          : errorMessage("internal"),
    });

  // The variable says whether "Ich habe bestätigt" was pressed, so a
  // refusal says why.
  const check = useMutation<SignInResult, Error, boolean>({
    mutationFn: () => login(email, password, { resendConfirmation: false }),
    onSuccess: signedIn,
    onError: (error, asked) => {
      if (!asked) return;
      if (error instanceof ApiError && error.code === "email_unverified")
        show({ tone: "neutral", message: t("register.notConfirmed") });
      else showError(error);
    },
  });

  const resend = useMutation({
    // Signing in to an unconfirmed account sends a fresh link.
    mutationFn: () => login(email, password),
    onSuccess: signedIn,
    onError: (error) => {
      if (error instanceof ApiError && error.code === "email_unverified") {
        start(RESEND_COOLDOWN_S);
        show({ tone: "success", message: t("page.newLinkSent") });
        return;
      }
      if (
        error instanceof ApiError &&
        error.code === "rate_limited" &&
        error.retryAfter
      )
        start(Math.ceil(error.retryAfter));
      showError(error);
    },
  });

  const busy = check.isPending || resend.isPending;
  const runCheck = (asked: boolean) => {
    if (busy) return;
    lastCheck.current = Date.now();
    check.mutate(asked);
  };
  const onReturn = useEffectEvent(() => {
    if (document.visibilityState !== "visible") return;
    if (Date.now() - lastCheck.current < CONFIRMATION_CHECK_MS) return;
    runCheck(false);
  });
  useEffect(() => {
    const listener = () => onReturn();
    window.addEventListener("focus", listener);
    document.addEventListener("visibilitychange", listener);
    return () => {
      window.removeEventListener("focus", listener);
      document.removeEventListener("visibilitychange", listener);
    };
  }, []);

  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {t("page.checkInbox")}
      </h1>
      <div className="auth-result">
        <p>
          <T
            catalog={auth}
            k="register.mailSent"
            params={{ email }}
            tags={{ b: (text) => <strong>{text}</strong> }}
          />
        </p>
        {isInviteRedirect(redirect) ? <p>{t("register.thenInvite")}</p> : null}
        <p className="auth-quiet">{t("page.noMail")}</p>
      </div>
      <div className="auth-actions">
        <Button
          variant="primary"
          size="lg"
          disabled={busy}
          pending={check.isPending && check.variables === true}
          pendingLabel={t("login.submitting")}
          onClick={() => runCheck(true)}
        >
          {t("register.confirmed")}
        </Button>
        <Button
          size="lg"
          disabled={seconds > 0 || check.isPending}
          pending={resend.isPending}
          pendingLabel={t("page.sending")}
          onClick={() => {
            lastCheck.current = Date.now();
            resend.mutate();
          }}
        >
          {seconds > 0 ? t("page.resendIn", { seconds }) : t("page.resendLink")}
        </Button>
        <InlineStatus status={status} />
        <Button variant="ghost" size="lg" onClick={onOtherAddress}>
          {t("page.otherAddress")}
        </Button>
      </div>
      <p className="auth-footer">
        <Link
          to="/login"
          search={redirect ? { redirect } : {}}
          className="auth-link"
        >
          {t("page.toSignIn")}
        </Link>
      </p>
    </section>
  );
}
