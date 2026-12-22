import { Field } from "../components/Field.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import "./serverDialogs.css";

/** The server's name, typed before the server is deleted or handed on. The
 * hint shows the name exactly as it has to be typed. */
export function ServerNameField({
  id,
  name,
  value,
  onChange,
}: {
  id: string;
  name: string;
  value: string;
  onChange: (value: string) => void;
}) {
  const t = useT(serverSettings);
  return (
    <div className="server-name-field">
      <Field
        id={id}
        label={t("confirmName.label")}
        hint={t("confirmName.hint", { name })}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  );
}
