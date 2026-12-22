// The body of a personal settings area. Loaded on its own, after the
// settings header and navigation (see UserSettingsPage).

import { BlockedArea } from "../blocks/BlockedArea.tsx";
import { FeedbackArea } from "../feedback/FeedbackArea.tsx";
import { MessageAlertSettings } from "../components/MessageAlertSettings.tsx";
import {
  LiveNoticeSetting,
  NotificationPrivacySetting,
} from "../components/NotificationPrivacy.tsx";
import { PresenceSetting } from "../components/PresenceSetting.tsx";
import { ReactionNoticeSetting } from "../components/ReactionNoticeSetting.tsx";
import { ServerNotificationLevels } from "../components/ServerNotificationLevels.tsx";
import { InstallApp } from "../pwa/InstallApp.tsx";
import { ThemesPanel } from "../theme/ThemesPanel.tsx";
import { DiagnosticsSection } from "../voice/DiagnosticsSection.tsx";
import { ShortcutSettings } from "../voice/ShortcutSettings.tsx";
import { MediaSettingsForm } from "../voice/VoiceSettings.tsx";
import { AboutArea } from "./AboutArea.tsx";
import { AdvancedArea } from "./AdvancedArea.tsx";
import { AppearanceSettings } from "./AppearanceSettings.tsx";
import { ChatSettings } from "./ChatSettings.tsx";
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
    case "blocked":
      return <BlockedArea />;
    case "feedback":
      return <FeedbackArea />;
    case "appearance":
      return <AppearanceSettings />;
    case "chat":
      return <ChatSettings />;
    case "themes":
      return <ThemesPanel />;
    case "audio":
      return (
        <>
          <MediaSettingsForm key={area} section={area} />
          <DiagnosticsSection />
        </>
      );
    case "video":
      return <MediaSettingsForm key={area} section={area} />;
    case "shortcuts":
      return <ShortcutSettings />;
    case "notifications":
      return (
        <>
          <MessageAlertSettings />
          <ReactionNoticeSetting />
          <LiveNoticeSetting />
          <ServerNotificationLevels />
          <NotificationPrivacySetting />
          <PresenceSetting />
        </>
      );
    case "privacy":
      return <PrivacyArea />;
    case "advanced":
      return <AdvancedArea />;
    case "app":
      return <InstallApp />;
    case "about":
      return <AboutArea />;
  }
}
