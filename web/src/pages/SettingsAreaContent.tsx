// The body of a personal settings page. Loaded on its own, after the
// settings header and navigation (see UserSettingsPage).

import { FeedbackArea } from "../feedback/FeedbackArea.tsx";
import { ThemesPanel } from "../theme/ThemesPanel.tsx";
import { CallSoundSettings } from "../voice/CallSoundSettings.tsx";
import { ShortcutSettings } from "../voice/ShortcutSettings.tsx";
import { VoiceDiagnostics } from "../voice/VoiceDiagnostics.tsx";
import { MediaSettingsForm } from "../voice/VoiceSettings.tsx";
import { AppArea } from "./AppArea.tsx";
import { AppearanceSettings } from "./AppearanceSettings.tsx";
import { DevicesArea } from "./DevicesArea.tsx";
import { NotificationSettings } from "./NotificationSettings.tsx";
import { PrivacyArea } from "./PrivacyArea.tsx";
import { ProfileArea } from "./ProfilePage.tsx";
import { SecurityArea } from "./SecurityArea.tsx";
import type { SettingsArea } from "./settingsAreas.ts";

export function SettingsAreaContent({ area }: { area: SettingsArea }) {
  switch (area) {
    case "profile":
      return <ProfileArea />;
    case "security":
      return <SecurityArea />;
    case "devices":
      return <DevicesArea />;
    case "privacy":
      return <PrivacyArea />;
    case "notifications":
      return <NotificationSettings />;
    case "sounds":
      return <CallSoundSettings />;
    case "media":
      return <MediaSettingsForm />;
    case "diagnostics":
      return <VoiceDiagnostics />;
    case "appearance":
      return <AppearanceSettings />;
    case "themes":
      return <ThemesPanel />;
    case "shortcuts":
      return <ShortcutSettings />;
    case "app":
      return <AppArea />;
    case "feedback":
      return <FeedbackArea />;
  }
}
