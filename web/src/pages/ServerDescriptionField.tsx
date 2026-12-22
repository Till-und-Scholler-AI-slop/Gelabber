import { useId } from "react";

import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { DESCRIPTION_MAX } from "../discover/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";

/** The description is one line: pasted line breaks become spaces. */
const oneLine = (value: string) => value.replace(/[\r\n]+/g, " ");

/** The server's one description (GEL-130), under "Allgemein" and in the
 * directory's form. */
export function ServerDescriptionField({
  value,
  hint,
  error,
  onChange,
}: {
  value: string;
  hint: string;
  error: string | undefined;
  onChange: (value: string) => void;
}) {
  const t = useT(serverSettings);
  const id = useId();
  const countId = `${id}-count`;
  const length = Array.from(value.trim()).length;
  const tooLong = length > DESCRIPTION_MAX;
  return (
    <FormField
      id={id}
      label={t("directory.description")}
      hint={hint}
      error={error}
    >
      <Textarea
        id={id}
        rows={3}
        value={value}
        onChange={(event) => onChange(oneLine(event.target.value))}
        invalid={Boolean(error) || tooLong}
        aria-describedby={fieldDescription(id, { error, hint, extra: countId })}
        className="resize-y"
      />
      <p id={countId} className={tooLong ? "ui-field-error" : "ui-hint"}>
        {t("directory.descriptionCount", {
          // Strings: counts stay unformatted, as on the profile.
          length: String(length),
          max: String(DESCRIPTION_MAX),
        })}
      </p>
    </FormField>
  );
}
