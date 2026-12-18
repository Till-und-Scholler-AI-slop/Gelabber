import { useMutation } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useRef, type ReactNode } from "react";

import { ApiError } from "../api/client.ts";
import { useLinkToken } from "../auth/mail.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { confirmEmailChange } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import { useFocusOnMount } from "../auth/useFocusOnMount.ts";
import { Button } from "../components/ui/Button.tsx";
import { T, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";

/**
 * Landing page of the link "E-Mail-Adresse ändern" mailed to the new
 * address (GEL-273). Opening it is the confirmation: it holds that inbox.
 * Works signed in or not; every device stays signed in.
 */
export function ConfirmEmailPage() {
  const t = useT(auth);
  const tc = useT(common);
  const token = useLinkToken();
  const mutation = useMutation({
    mutationFn: () => confirmEmailChange(token),
  });
  // Once per page, also when development mode runs the effect twice.
  const started = useRef(false);
  useEffect(() => {
    if (started.current || token === "") return;
    started.current = true;
    mutation.mutate();
  }, [token, mutation]);

  if (token === "" || isCode(mutation.error, "token_invalid")) {
    return (
      <Outcome key="expired" title={t("page.linkExpired")}>
        <p>{errorMessage("token_invalid")}</p>
        <p className="auth-quiet">{t("confirmEmail.askAgain")}</p>
      </Outcome>
    );
  }
  if (isCode(mutation.error, "email_taken")) {
    return (
      <Outcome key="taken" title={t("confirmEmail.takenTitle")}>
        <p>{t("confirmEmail.taken")}</p>
        <p className="auth-quiet">{t("confirmEmail.askAgain")}</p>
      </Outcome>
    );
  }
  if (mutation.error) {
    return (
      <Outcome
        key="failed"
        title={t("confirmEmail.failedTitle")}
        retry={
          <Button onClick={() => mutation.mutate()}>{tc("tryAgain")}</Button>
        }
      >
        <p role="alert">
          {mutation.error instanceof ApiError
            ? apiErrorMessage(mutation.error)
            : errorMessage("internal")}
        </p>
      </Outcome>
    );
  }
  if (mutation.isSuccess) {
    return (
      <Outcome key="done" title={t("confirmEmail.doneTitle")}>
        <p>
          <T
            catalog={auth}
            k="confirmEmail.done"
            params={{ email: mutation.data }}
            tags={{ b: (text) => <strong>{text}</strong> }}
          />
        </p>
        <p className="auth-quiet">{t("confirmEmail.doneHint")}</p>
      </Outcome>
    );
  }
  return (
    <section className="lr-auth-card" aria-busy="true">
      <h1>{t("confirmEmail.title")}</h1>
      <p className="auth-lead">{t("confirmEmail.confirming")}</p>
    </section>
  );
}

function isCode(error: unknown, code: ApiError["code"]): boolean {
  return error instanceof ApiError && error.code === code;
}

/** What came of the link, with the way on: Sicherheit or the sign-in. */
function Outcome({
  title,
  retry,
  children,
}: {
  title: string;
  retry?: ReactNode;
  children: ReactNode;
}) {
  const t = useT(auth);
  const signedIn = useSession((state) => state.status === "authenticated");
  const heading = useFocusOnMount<HTMLHeadingElement>();
  return (
    <section className="lr-auth-card">
      <h1 ref={heading} tabIndex={-1}>
        {title}
      </h1>
      <div className="auth-result">{children}</div>
      <div className="auth-actions">
        {retry}
        {signedIn ? (
          <Link
            to="/settings/$area"
            params={{ area: "security" }}
            className="auth-link self-start"
          >
            {t("reset.toSecurity")}
          </Link>
        ) : (
          <Link to="/login" className="auth-link self-start">
            {t("page.toSignIn")}
          </Link>
        )}
      </div>
    </section>
  );
}
