import { useMutation } from "@tanstack/react-query";
import { Link, useSearch } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { useAccountMailStatus } from "../auth/mail.ts";
import { errorText } from "../auth/errorText.ts";
import { fieldMessage, validateEmail } from "../auth/rules.ts";
import { requestPasswordReset, useSession } from "../auth/session.ts";
import { RESEND_COOLDOWN_S, useCooldown } from "../auth/useCooldown.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { legalPageUrl, usePublicPages } from "../public/pages.ts";

export function ForgotPasswordPage() {
  const t = useT(auth);
  const search = useSearch({ from: "/auth/forgot-password" });
  const signedIn = useSession((state) => state.user?.email);
  const [email, setEmail] = useState(search.email ?? signedIn ?? "");
  const [sentTo, setSentTo] = useState<string | null>(null);
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const mutation = useMutation({
    mutationFn: () => requestPasswordReset(email),
    onSuccess: () => setSentTo(email.trim()),
    onError: fromError,
  });
  // No mailer: the server says so, or answers the request 404 (GEL-219).
  const mailOff =
    useAccountMailStatus() === false ||
    (mutation.error instanceof ApiError && mutation.error.code === "not_found");

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateEmail(email);
    if (code) {
      setFields({ email: fieldMessage("email", code) });
      return;
    }
    mutation.mutate();
  };

  if (mailOff) return <ResetNeedsOperator />;

  if (sentTo !== null) {
    return (
      <ResetMailSent
        email={sentTo}
        onOtherAddress={() => {
          setSentTo(null);
          requestAnimationFrame(() =>
            form.current?.querySelector<HTMLInputElement>("#email")?.focus(),
          );
        }}
      />
    );
  }

  return (
    <section className="lr-auth-card">
      <h1>{t("forgot.title")}</h1>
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
        <FormError message={errors.form} reference={errors.reference} />
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("page.sending")}
          cooldown={cooldown}
        >
          {t("forgot.submit")}
        </SubmitButton>
      </form>
      <p className="auth-footer">
        <Link to="/login" className="auth-link">
          {t("page.backToSignIn")}
        </Link>
      </p>
    </section>
  );
}

/** Without mail there is no link to send: the operator resets the password,
 * and the imprint, where there is one, says how to reach them. */
function ResetNeedsOperator() {
  const t = useT(auth);
  const locale = useCurrentLocale();
  const { imprint } = usePublicPages().legal;
  const contact = imprint && legalPageUrl(imprint, locale);
  return (
    <section className="lr-auth-card">
      <h1>{t("forgot.title")}</h1>
      <p className="auth-lead">{t("forgot.noMail")}</p>
      {contact ? (
        <div className="auth-actions">
          <a
            href={contact}
            className={buttonClass({ variant: "primary", size: "lg" })}
          >
            {t("forgot.contact")}
          </a>
        </div>
      ) : null}
      <p className="auth-footer">
        <Link to="/login" className="auth-link">
          {t("page.backToSignIn")}
        </Link>
      </p>
    </section>
  );
}

export function ResetMailSent({
  email,
  onOtherAddress,
}: {
  email: string;
  onOtherAddress: () => void;
}) {
  const t = useT(auth);
  const heading = useFocusOnMount<HTMLHeadingElement>();
  // The first mail just went out.
  const { seconds, start } = useCooldown(RESEND_COOLDOWN_S);
  const { status, show } = useInlineStatus();
  const resend = useMutation({
    mutationFn: () => requestPasswordReset(email),
    onSuccess: () => {
      start(RESEND_COOLDOWN_S);
      show({ tone: "success", message: t("page.newLinkSent") });
    },
    onError: (error) => {
      if (
        error instanceof ApiError &&
        error.code === "rate_limited" &&
        error.retryAfter
      )
        start(Math.ceil(error.retryAfter));
      show({
        tone: "error",
        message: errorText(error),
      });
    },
  });

  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {t("page.checkInbox")}
      </h1>
      <div className="auth-result">
        <p>{t("forgot.mailSent")}</p>
        <p className="auth-quiet">{t("page.noMail")}</p>
      </div>
      <div className="auth-actions">
        <Button
          size="lg"
          disabled={seconds > 0}
          pending={resend.isPending}
          pendingLabel={t("page.sending")}
          onClick={() => resend.mutate()}
        >
          {seconds > 0 ? t("page.resendIn", { seconds }) : t("page.resendLink")}
        </Button>
        <InlineStatus status={status} />
        <Button variant="ghost" size="lg" onClick={onOtherAddress}>
          {t("page.otherAddress")}
        </Button>
      </div>
      <p className="auth-footer">
        <Link to="/login" className="auth-link">
          {t("page.backToSignIn")}
        </Link>
      </p>
    </section>
  );
}
