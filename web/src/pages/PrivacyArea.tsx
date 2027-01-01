// Settings › Privatsphäre: who may send the account message and friend
// requests (GEL-320) and who sees its whole profile card (GEL-102); whom it
// blocks (#565); the domains whose links open without asking (GEL-161); and
// what a notification and this browser keep to themselves.

import { useState } from "react";

import {
  FRIEND_REQUESTS_FROM,
  useChangeRequestPrivacy,
  useRequestPrivacy,
} from "../account/privacy.ts";
import { BlockedPeople } from "../blocks/BlockedArea.tsx";
import {
  SelectRow,
  SettingRow,
  SettingsGroup,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { forgetDomain, useTrustedDomains } from "../messages/externalLinks.tsx";
import {
  useChangeNotificationPrivacy,
  useNotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { chooseSaving, useSavesConversations } from "../saved/preference.ts";

export function PrivacyArea() {
  const t = useT(settings);
  return (
    <>
      <RequestPrivacy />
      <SettingsGroup setting="blocked" title={t("privacy.blocked.title")}>
        <BlockedPeople />
      </SettingsGroup>
      <TrustedDomains />
      <NotificationPrivacy />
      <SettingsGroup>
        <SwitchRow
          setting="saved-conversations"
          label={t("privacy.saved.switch")}
          hint={t("privacy.saved.hint")}
          checked={useSavesConversations()}
          onChange={chooseSaving}
        />
      </SettingsGroup>
    </>
  );
}

function RequestPrivacy() {
  const t = useT(settings);
  const { data } = useRequestPrivacy();
  const change = useChangeRequestPrivacy();
  return (
    <SettingsGroup setting="requests" title={t("privacy.requests.title")}>
      <SwitchRow
        setting="message-requests"
        label={t("privacy.requests.messages")}
        hint={t("privacy.requests.messagesHint")}
        checked={data?.message_requests ?? false}
        disabled={!data}
        onChange={(message_requests) => change.mutate({ message_requests })}
      />
      <SelectRow
        setting="friend-requests"
        label={t("privacy.requests.friends")}
        options={FRIEND_REQUESTS_FROM.map((value) => ({
          value,
          label: t(`privacy.requests.friends.${value}`),
        }))}
        value={data?.friend_requests}
        disabled={!data}
        onChange={(friend_requests) => change.mutate({ friend_requests })}
      />
      <SwitchRow
        setting="card-friends-only"
        label={t("privacy.card.friendsOnly")}
        hint={t("privacy.card.friendsOnlyHint")}
        checked={data?.card_friends_only ?? false}
        disabled={!data}
        onChange={(card_friends_only) => change.mutate({ card_friends_only })}
      />
      {change.isError && (
        <p role="alert" className="ui-field-error">
          {t("privacy.requests.failed")}
        </p>
      )}
    </SettingsGroup>
  );
}

function TrustedDomains() {
  const t = useT(settings);
  const tc = useT(common);
  const domains = useTrustedDomains((state) => state.domains);
  return (
    <SettingsGroup setting="trusted-domains" title={t("privacy.trusted.title")}>
      {domains.length === 0 ? (
        <p className="setting-hint">{t("privacy.trusted.empty")}</p>
      ) : (
        domains.map((domain) => (
          <SettingRow key={domain} label={domain}>
            <Button size="sm" onClick={() => forgetDomain(domain)}>
              {tc("remove")}
            </Button>
          </SettingRow>
        ))
      )}
    </SettingsGroup>
  );
}

/** Notifications without the message, on every device (#268). */
export function NotificationPrivacy() {
  const t = useT(notifications);
  const { data } = useNotificationPrivacy();
  const change = useChangeNotificationPrivacy();
  const [state, setState] = useState<"idle" | "saving" | "failed">("idle");
  return (
    <SettingsGroup title={t("privacy.title")}>
      <SwitchRow
        setting="lock-screen"
        label={t("privacy.hideContent")}
        hint={t("privacy.hideContentHint")}
        checked={data?.hide_content ?? false}
        disabled={!data || state === "saving"}
        onChange={(hide_content) => {
          setState("saving");
          change({ hide_content }).then(
            () => setState("idle"),
            () => setState("failed"),
          );
        }}
      />
      {state === "failed" && (
        <p role="alert" className="ui-field-error">
          {t("privacy.failed")}
        </p>
      )}
    </SettingsGroup>
  );
}
