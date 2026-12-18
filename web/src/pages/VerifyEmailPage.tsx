import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { afterSignIn } from "../auth/codeStep.ts";
import { useLinkToken } from "../auth/mail.ts";
import { takePendingRedirect } from "../auth/redirect.ts";
import { deactivationOf, type Deactivation } from "../auth/restore.ts";
import { fieldMessage } from "../auth/rules.ts";
import { verifyEmail } from "../auth/session.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { notify } from "../components/toasts.ts";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { RestoreAccountDialog } from "./RestoreAccountDialog.tsx";

/**
 * Landing page of the confirmation mail. Confirming takes the account's
 * password: the link alone must not hand someone an account a stranger
 * registered with their address, nor get used up by a mail scanner.
 * Afterwards it continues to the invite the account was made for, if any.
 */
export function VerifyEmailPage() {
  const t = useT(auth);
  const navigate = useNavigate();
  const token = useLinkToken();
  const [password, setPassword] = useState("");
  const [deadLink, setDeadLink] = useState(token === "");
  // The password of a confirmation refused for a deactivated account
  // (GEL-287); the link still holds, and the same confirmation goes again
  // with `restore`.
  const [deactivated, setDeactivated] = useState<
    ({ password: string } & Deactivation) | null
  >(null);
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const mutation = useMutation({
    mutationFn: (sent: { password: string; restore?: boolean }) =>
      verifyEmail(token, sent.password, { restore: sent.restore }),
    onSuccess: (signedIn) => {
      notify(translate(auth, "verify.done"));
      void navigate({
        href: afterSignIn(signedIn, takePendingRedirect()),
        replace: true,
      });
    },
    onError: (error, sent) => {
      const deactivation = deactivationOf(error);
      if (deactivation) {
        setDeactivated({ password: sent.password, ...deactivation });
        return;
      }
      setDeactivated(null);
      if (error instanceof ApiError && error.code === "token_invalid") {
        setDeadLink(true);
        return;
      }
      fromError(error);
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (password.length === 0) {
      setFields({ password: fieldMessage("password", "required") });
      return;
    }
    mutation.mutate({ password });
  };

  if (deadLink) return <DeadVerifyLink />;

  return (
    <section className="lr-auth-card">
      <h1>{t("verify.title")}</h1>
      <p className="auth-lead">{t("verify.lead")}</p>
      <form ref={form} onSubmit={onSubmit} noValidate className="auth-form">
        <PasswordField
          id="password"
          label={t("fieldLabel.password")}
          autoComplete="current-password"
          autoFocus
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            clearField("password");
          }}
          error={errors.fields.password}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("verify.submitting")}
          cooldown={cooldown}
        >
          {t("verify.submit")}
        </SubmitButton>
        <p className="auth-recovery">
          <Link to="/forgot-password" className="auth-link">
            {t("page.forgotPassword")}
          </Link>
        </p>
      </form>
      <RestoreAccountDialog
        refused={deactivated}
        pending={mutation.isPending}
        onRestore={(sent) =>
          mutation.mutate({ password: sent.password, restore: true })
        }
        onCancel={() => setDeactivated(null)}
      />
    </section>
  );
}

function DeadVerifyLink() {
  const t = useT(auth);
  const heading = useFocusOnMount<HTMLHeadingElement>();
  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {t("page.linkExpired")}
      </h1>
      <div className="auth-result">
        <p>{t("page.linkUsed")}</p>
        <p className="auth-quiet">{t("verify.signInForNew")}</p>
      </div>
      <div className="auth-actions">
        <Link to="/login" className="auth-link self-start">
          {t("page.toSignIn")}
        </Link>
      </div>
    </section>
  );
}
