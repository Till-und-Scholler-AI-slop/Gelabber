// Einstellungen → Datenschutz: who may send the account message and friend
// requests (GEL-320) and who sees its whole profile card (GEL-102), kept in
// the account; and on this device, whether it keeps conversations (GEL-339)
// and the domains whose links open without asking (GEL-161).

import { useId } from "react";

import {
  FRIEND_REQUESTS_FROM,
  useChangeRequestPrivacy,
  useRequestPrivacy,
} from "../account/privacy.ts";
import { ScopeTag, SettingsGroup } from "../components/SettingsGroup.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { forgetDomain, useTrustedDomains } from "../messages/externalLinks.tsx";
import { chooseSaving, useSavesConversations } from "../saved/preference.ts";
import { useSettingsSection } from "./settingsSection.ts";

export function PrivacyArea() {
  return (
    <>
      <RequestPrivacy />
      <SavedConversations />
      <TrustedDomains />
    </>
  );
}

function RequestPrivacy() {
  const t = useT(settings);
  const { data } = useRequestPrivacy();
  const change = useChangeRequestPrivacy();
  const selectId = useId();
  return (
    <SettingsGroup
      section="requests"
      title={t("privacy.requests.title")}
      scope="account"
    >
      <Switch
        className="settings-row"
        label={t("privacy.requests.messages")}
        description={t("privacy.requests.messagesHint")}
        checked={data?.message_requests ?? false}
        disabled={!data}
        onChange={(event) =>
          change.mutate({ message_requests: event.target.checked })
        }
      />
      <div className="settings-row settings-row--stacked">
        <label htmlFor={selectId} className="ui-choice-text">
          {t("privacy.requests.friends")}
          <small>{t("privacy.requests.friendsHint")}</small>
        </label>
        <Select
          id={selectId}
          value={data?.friend_requests ?? ""}
          disabled={!data}
          onChange={(event) => {
            const choice = FRIEND_REQUESTS_FROM.find(
              (from) => from === event.target.value,
            );
            if (choice) change.mutate({ friend_requests: choice });
          }}
        >
          {data ? null : <option value="" />}
          {FRIEND_REQUESTS_FROM.map((from) => (
            <option key={from} value={from}>
              {t(`privacy.requests.friends.${from}`)}
            </option>
          ))}
        </Select>
      </div>
      <Switch
        className="settings-row"
        label={t("privacy.card.friendsOnly")}
        description={t("privacy.card.friendsOnlyHint")}
        checked={data?.card_friends_only ?? false}
        disabled={!data}
        onChange={(event) =>
          change.mutate({ card_friends_only: event.target.checked })
        }
      />
      {change.isError && (
        <p role="alert" className="ui-field-error">
          {t("privacy.requests.failed")}
        </p>
      )}
    </SettingsGroup>
  );
}

function SavedConversations() {
  const t = useT(settings);
  return (
    <SettingsGroup
      section="saved-conversations"
      title={t("privacy.saved.title")}
      scope="device"
    >
      <Switch
        className="settings-row"
        label={t("privacy.saved.switch")}
        description={t("privacy.saved.hint")}
        checked={useSavesConversations()}
        onChange={(event) => chooseSaving(event.target.checked)}
      />
    </SettingsGroup>
  );
}

function TrustedDomains() {
  const t = useT(settings);
  const domains = useTrustedDomains((state) => state.domains);
  const heading = useSettingsSection<HTMLHeadingElement>("trusted-domains");
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby={heading.id}
    >
      <h3 {...heading} className="settings-group-legend settings-group-title">
        <span>{t("privacy.trusted.title")}</span>
        <ScopeTag scope="device" />
      </h3>
      <p className="settings-hint">{t("privacy.trusted.hint")}</p>
      <ul className="settings-action-list">
        {domains.length === 0 ? (
          <li className="settings-action-list__state settings-hint">
            {t("privacy.trusted.empty")}
          </li>
        ) : (
          domains.map((domain) => <DomainRow key={domain} domain={domain} />)
        )}
      </ul>
    </section>
  );
}

function DomainRow({ domain }: { domain: string }) {
  const t = useT(common);
  const id = useId();
  return (
    <li className="settings-action-row">
      <span id={id} className="settings-action-row__title">
        {domain}
      </span>
      <Button
        size="sm"
        aria-describedby={id}
        onClick={() => forgetDomain(domain)}
      >
        {t("remove")}
      </Button>
    </li>
  );
}
