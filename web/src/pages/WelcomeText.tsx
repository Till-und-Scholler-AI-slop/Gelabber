// "Willkommenstext" in the server settings (GEL-156).

import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { CONTENT_MAX } from "../messages/rules.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerTextForm } from "./ServerTextForm.tsx";

export function WelcomeText({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  return (
    <ServerTextForm
      server={server}
      field="welcome_text"
      saved={server.welcome?.text ?? ""}
      max={CONTENT_MAX}
      label={t("welcomeText.label")}
      hint={t("welcomeText.hint")}
    />
  );
}
