import "./settingsRows.css";
import { Input } from "./ui/Input.tsx";

/** A field in its place on the card: text until it is pointed at. */
export function PlacedField({
  id,
  setting,
  label,
  className,
  value,
  onChange,
  error,
  ...input
}: {
  id: string;
  setting?: string;
  label: string;
  className?: string;
  value: string;
  onChange: (value: string) => void;
  error: string | undefined;
  placeholder?: string;
  maxLength: number;
  autoComplete?: string;
}) {
  return (
    <div data-setting={setting}>
      <Input
        bare
        id={id}
        type="text"
        aria-label={label}
        className={["placed-field", className].filter(Boolean).join(" ")}
        value={value}
        invalid={Boolean(error)}
        aria-describedby={error ? `${id}-error` : undefined}
        onChange={(event) => onChange(event.target.value)}
        {...input}
      />
      {error ? (
        <p id={`${id}-error`} className="ui-field-error">
          {error}
        </p>
      ) : null}
    </div>
  );
}
