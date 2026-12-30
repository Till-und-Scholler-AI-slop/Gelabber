// What a request to join is asked (GEL-150): the question and whether it
// needs a message, for the entry in the directory and for "Beitritt nur mit
// Freigabe" (GEL-153).

import { useId } from "react";

import { SettingRow, SwitchRow } from "../components/SettingsRows.tsx";
import { Input } from "../components/ui/Input.tsx";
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
  return (
    <>
      <SettingRow
        setting="prompt"
        label={t("directory.prompt")}
        htmlFor={id}
        status={error ? { tone: "error", message: error } : undefined}
        wide
      >
        <Input
          id={id}
          className="w-full"
          value={prompt}
          autoComplete="off"
          onChange={(event) => onPrompt(event.target.value)}
          invalid={Boolean(error)}
          aria-describedby={`${id}-status`}
        />
      </SettingRow>
      <SwitchRow
        setting="message-required"
        label={t("directory.messageRequired")}
        checked={required}
        onChange={onRequired}
      />
    </>
  );
}
