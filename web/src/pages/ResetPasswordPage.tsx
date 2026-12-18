import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { afterSignIn, asksForCode } from "../auth/codeStep.ts";
import { useLinkToken } from "../auth/mail.ts";
import { takePendingRedirect } from "../auth/redirect.ts";
import { deactivationOf, type Deactivation } from "../auth/restore.ts";
import { PASSWORD_MIN, fieldMessage, validatePassword } from "../auth/rules.ts";
import { resetPassword } from "../auth/session.ts";
import { SECURITY_PATH } from "../auth/signInMethods.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { ERROR_MS, notify } from "../components/toasts.ts";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { RestoreAccountDialog } from "./RestoreAccountDialog.tsx";

export function ResetPasswordPage() {
  const t = useT(auth);
  const navigate = useNavigate();
  const token = useLinkToken();
  const [password, setPassword] = useState("");
  const [deadLink, setDeadLink] = useState(token === "");
  // The new password of a reset refused for a deactivated account
  // (GEL-287); the link still holds, and the same reset goes again with
  // `restore`.
  const [deactivated, setDeactivated] = useState<
    ({ password: string } & Deactivation) | null
  >(null);
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const mutation = useMutation({
    mutationFn: (sent: { password: string; restore?: boolean }) =>
      resetPassword(token, sent.password, { restore: sent.restore }),
    onSuccess: ({ signedIn, providersRemoved }) => {
      const done = translate(auth, "reset.done");
      if (providersRemoved === 0) notify(done);
      else
        notify(`${done} ${translate(auth, "reset.providersRemoved")}`, {
          // Still signed out while a code is asked.
          action: asksForCode(signedIn)
            ? undefined
            : {
                label: translate(auth, "reset.toSecurity"),
                onClick: () => void navigate({ href: SECURITY_PATH }),
              },
          duration: ERROR_MS,
        });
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
    const code = validatePassword(password);
    if (code) {
      setFields({ password: fieldMessage("password", code) });
      return;
    }
    mutation.mutate({ password });
  };

  if (deadLink) return <DeadResetLink />;

  return (
    <section className="lr-auth-card">
      <h1>{t("reset.title")}</h1>
      <p className="auth-lead">{t("reset.lead")}</p>
      <form ref={form} onSubmit={onSubmit} noValidate className="auth-form">
        <PasswordField
          id="password"
          label={t("reset.passwordLabel")}
          autoComplete="new-password"
          autoFocus
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            clearField("password");
          }}
          error={errors.fields.password}
          hint={t("page.passwordHint", { min: PASSWORD_MIN })}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("reset.submitting")}
          cooldown={cooldown}
        >
          {t("reset.submit")}
        </SubmitButton>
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

function DeadResetLink() {
  const t = useT(auth);
  const heading = useFocusOnMount<HTMLHeadingElement>();
  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {t("page.linkExpired")}
      </h1>
      <div className="auth-result">
        <p>{t("page.linkUsed")}</p>
      </div>
      <div className="auth-actions">
        <Link to="/forgot-password" className="auth-link self-start">
          {t("reset.requestNew")}
        </Link>
      </div>
    </section>
  );
}
