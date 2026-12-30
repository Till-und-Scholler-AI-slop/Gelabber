import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import reactRefresh from "eslint-plugin-react-refresh";
import tseslint from "typescript-eslint";
import noLiteralUiText from "./eslint-rules/no-literal-ui-text.js";
import noModuleState from "./eslint-rules/no-module-state.js";

// typescript-eslint 8.x has no TS 7 API. `npm run lint` loads
// eslint-ts6-register.cjs so this package sees @typescript/typescript6.

export default tseslint.config(
  { ignores: ["dist", "eslint-ts6-register.cjs"] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["**/*.{ts,tsx}"],
    plugins: {
      "react-hooks": reactHooks,
      "react-refresh": reactRefresh,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "react-refresh/only-export-components": [
        "warn",
        { allowConstantExport: true },
      ],
      // `{ a, b, ...rest }` leaves a and b out of rest.
      "@typescript-eslint/no-unused-vars": [
        "error",
        { ignoreRestSiblings: true },
      ],
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["**/*.test.*", "src/i18n/catalogs/**"],
    plugins: { gelabber: { rules: { "no-literal-ui-text": noLiteralUiText } } },
    rules: { "gelabber/no-literal-ui-text": "error" },
  },
  // Every date and time follows the account's language and time format
  // (GEL-260). The landing page has no account.
  {
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["**/*.test.*", "src/i18n/format.ts", "src/public/**"],
    rules: {
      "no-restricted-properties": [
        "error",
        ...[
          { object: "Intl", property: "DateTimeFormat" },
          { property: "toLocaleTimeString" },
          { property: "toLocaleDateString" },
        ].map((banned) => ({
          ...banned,
          message: "Use formatDate or formatTime from src/i18n/format.ts.",
        })),
      ],
    },
  },
  // The voice session's modules keep their state on the session object, which
  // resetVoiceForTests replaces; sessionState.ts holds that object as `voice`.
  {
    files: [
      "src/voice/session.ts",
      "src/voice/sessionState.ts",
      "src/voice/callMicrophone.ts",
      "src/voice/localVideo.ts",
      "src/voice/localSourceAudio.ts",
      "src/voice/receivedAudio.ts",
      "src/voice/videoLimits.ts",
    ],
    plugins: { voice: { rules: { "no-module-state": noModuleState } } },
    rules: { "voice/no-module-state": "error" },
  },
  {
    files: ["src/voice/sessionState.ts"],
    rules: { "voice/no-module-state": ["error", { allow: ["voice"] }] },
  },
  // Text fields come from components/ui (Input, Textarea, Select, with
  // FieldShell around several parts), so every field has the same one
  // frame and one focus style on the --lr-field-* tokens (#561).
  // Checkboxes, radios, sliders, file and colour pickers stay native.
  // The prerendered public pages ship without ui.css and style their few
  // fields in public.css on the same tokens.
  {
    files: ["src/**/*.tsx"],
    ignores: ["**/*.test.*", "src/components/ui/**", "src/public/**"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "JSXOpeningElement[name.name='input']:not(:has(JSXAttribute[name.name='type'][value.value=/^(checkbox|radio|range|file|color|hidden)$/]))",
          message:
            "A text field is <Input> from components/ui (bare inside a <FieldShell>), #561.",
        },
        {
          selector: "JSXOpeningElement[name.name=/^(textarea|select)$/]",
          message: "Use <Textarea> or <Select> from components/ui, #561.",
        },
      ],
    },
  },
);
