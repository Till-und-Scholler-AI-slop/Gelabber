import { useMutation } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { useLinkToken } from "../auth/mail.ts";
import { isDeadToken } from "../auth/nameStep.ts";
import { fieldMessage } from "../auth/rules.ts";
import { signInWithCode } from "../auth/session.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { CodeField } from "../components/CodeField.tsx";
import { FormError } from "../components/FormError.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";

/**
 * The second step of signing in to an account with two-factor sign-in
 * (GEL-258), after a password, a mailed link or a provider: a code of the
 * authenticator app or a recovery code. The first step's ticket comes in
 * the fragment; only with a code does this tab get signed in.
 */
export function SignInCodePage() {
  const t = useT(auth);
  const navigate = useNavigate();
  const { redirect } = useSearch({ from: "/auth/sign-in/code" });
  const ticket = useLinkToken("ticket");
  const [code, setCode] = useState("");
  const [expired, setExpired] = useState(ticket === "");
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const mutation = useMutation({
    mutationFn: () => signInWithCode(ticket, code.trim()),
    onSuccess: () => void navigate({ href: redirect ?? "/", replace: true }),
    onError: (error) => {
      if (isDeadToken(error)) setExpired(true);
      else fromError(error);
    },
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

  if (expired) return <ExpiredSignIn redirect={redirect} />;

  return (
    <section className="lr-auth-card">
      <h1>{t("signInCode.title")}</h1>
      <p className="auth-lead">{t("signInCode.lead")}</p>
      <form ref={form} onSubmit={onSubmit} noValidate className="auth-form">
        <CodeField
          id="code"
          label={t("fieldLabel.code")}
          hint={t("signInCode.hint")}
          autoFocus
          value={code}
          onChange={(value) => {
            setCode(value);
            clearField("code");
          }}
          error={errors.fields.code}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <SubmitButton
          size="lg"
          pending={mutation.isPending}
          pendingLabel={t("login.submitting")}
          cooldown={cooldown}
        >
          {t("login.submit")}
        </SubmitButton>
        <p className="auth-recovery">
          <Link
            to="/login"
            search={redirect ? { redirect } : {}}
            className="auth-link"
          >
            {t("page.backToSignIn")}
          </Link>
        </p>
      </form>
    </section>
  );
}

/** The ticket is gone: used, expired or never there. */
function ExpiredSignIn({ redirect }: { redirect: string | undefined }) {
  const t = useT(auth);
  const heading = useFocusOnMount<HTMLHeadingElement>();
  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {t("signInName.expiredTitle")}
      </h1>
      <div className="auth-result">
        <p>{t("signInCode.expired")}</p>
      </div>
      <div className="auth-actions">
        <Link
          to="/login"
          search={redirect ? { redirect } : {}}
          className="auth-link self-start"
        >
          {t("page.toSignIn")}
        </Link>
      </div>
    </section>
  );
}
