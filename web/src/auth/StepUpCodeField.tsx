import { CodeField } from "../components/CodeField.tsx";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import type { useStepUpCode } from "./useStepUpCode.ts";

/**
 * The code field of a dialog that asks for one while two-factor sign-in is
 * on (GEL-258); nothing otherwise.
 */
export function StepUpCodeField({
  code,
  error,
  onChange,
}: {
  code: ReturnType<typeof useStepUpCode>;
  error: string | undefined;
  onChange: () => void;
}) {
  const t = useT(settings);
  if (!code.shown) return null;
  return (
    <CodeField
      id="step_up_code"
      label={t("security.twoFactor.code")}
      hint={t("security.twoFactor.codeHint")}
      value={code.value}
      onChange={(value) => {
        code.setValue(value);
        onChange();
      }}
      error={error}
    />
  );
}
