import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { Field } from "./Field.tsx";

/** "Benutzername" in every form that sets one (GEL-269). */
export function UsernameField({
  id = "username",
  value,
  onChange,
  error,
  hint,
  autoFocus,
}: {
  id?: string;
  value: string;
  onChange: (value: string) => void;
  error: string | undefined;
  hint?: string;
  autoFocus?: boolean;
}) {
  const t = useT(auth);
  return (
    <Field
      id={id}
      label={t("fieldLabel.username")}
      type="text"
      // Not "username": a password manager signs in with the address.
      autoComplete="off"
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      autoFocus={autoFocus}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      error={error}
      hint={hint}
    />
  );
}
