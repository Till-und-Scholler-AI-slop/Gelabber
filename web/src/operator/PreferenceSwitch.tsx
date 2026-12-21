import { notifyError } from "../components/toasts.ts";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import * as remote from "./api.ts";
import { useOperatorAction, useOperatorOverview } from "./queries.ts";
import type { OperatorPreferences } from "./types.ts";

/** One of the operator's own preferences: saved at once, for their account
 * alone. */
export function PreferenceSwitch({
  preference,
  label,
  description,
}: {
  preference: keyof OperatorPreferences;
  label: string;
  description: string;
}) {
  const t = useT(operator);
  const overview = useOperatorOverview().data;
  const update = useOperatorAction(remote.updatePreferences);
  if (!overview) return null;
  return (
    <Switch
      className="operator-preference"
      label={label}
      description={description}
      checked={
        (update.isPending ? update.variables[preference] : undefined) ??
        overview[preference]
      }
      disabled={update.isPending}
      onChange={(event) =>
        update.mutate(
          { [preference]: event.target.checked },
          { onError: (error) => notifyError(error, t("preference.failed")) },
        )
      }
    />
  );
}
