import { Field } from "./Field.tsx";

/**
 * The field for a two-factor code (GEL-258): one of the authenticator app,
 * which a phone may fill in, or a recovery code, which has letters.
 */
export function CodeField({
  id,
  label,
  hint,
  value,
  onChange,
  error,
  autoFocus,
  digits,
}: {
  id: string;
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  error: string | undefined;
  autoFocus?: boolean;
  /** Only the app's six digits are taken here, so phones show digits. */
  digits?: boolean;
}) {
  return (
    <Field
      id={id}
      label={label}
      hint={hint}
      type="text"
      autoComplete="one-time-code"
      autoCapitalize="none"
      spellCheck={false}
      inputMode={digits ? "numeric" : undefined}
      autoFocus={autoFocus}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      error={error}
    />
  );
}
