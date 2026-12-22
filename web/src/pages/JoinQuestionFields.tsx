// What a request to join is asked (GEL-150): the question and whether it
// needs a message. The listing form has the two fields, and so has the form
// of "Neue Mitglieder brauchen eine Freigabe" (GEL-153).

import { useId } from "react";

import { FormField } from "../components/ui/FormField.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { Input } from "../components/ui/Input.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";

export function JoinQuestionFields({
  prompt,
  required,
  error,
  onPrompt,
  onRequired,
}: {
  prompt: string;
  required: boolean;
  error: string | undefined;
  onPrompt: (prompt: string) => void;
  onRequired: (required: boolean) => void;
}) {
  const t = useT(serverSettings);
  const id = useId();
  const hint = t("directory.promptHint");
  return (
    <>
      <FormField
        id={id}
        label={t("directory.prompt")}
        hint={hint}
        error={error}
      >
        <Input
          id={id}
          value={prompt}
          autoComplete="off"
          onChange={(event) => onPrompt(event.target.value)}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(id, { error, hint })}
        />
      </FormField>
      <Switch
        label={t("directory.messageRequired")}
        checked={required}
        onChange={(event) => onRequired(event.target.checked)}
      />
    </>
  );
}
