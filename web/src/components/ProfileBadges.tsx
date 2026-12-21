import { useId } from "react";

import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { ALL_BADGES, type ProfileBadge } from "../profile/badges.ts";
import { CrownIcon, ShieldIcon, StarIcon } from "./Icons.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";
import "./profileBadges.css";

const ICONS = { operator: ShieldIcon, owner: CrownIcon, age: StarIcon };

/** What a badge is called, what it means on a card, and how one gets it. */
function useBadgeTexts(badge: ProfileBadge) {
  const t = useT(members);
  switch (badge.kind) {
    case "operator":
      return {
        name: t("badge.operator"),
        meaning: t("badge.operator.meaning"),
        how: t("badge.operator.how"),
      };
    case "owner":
      return {
        name: t("badge.owner"),
        meaning: t("badge.owner.meaning"),
        how: t("badge.owner.how"),
      };
    case "age": {
      const count = { count: badge.years };
      return {
        name: t("badge.age", count),
        meaning: t("badge.age.meaning", count),
        how: t("badge.age.how", count),
      };
    }
  }
}

function BadgeMark({ badge }: { badge: ProfileBadge }) {
  const Icon = ICONS[badge.kind];
  return (
    <>
      <Icon size={14} />
      {badge.kind === "age" ? <span>{badge.years}</span> : null}
    </>
  );
}

/** The row under the name on a profile card; none without a badge. */
export function ProfileBadges({ badges }: { badges: readonly ProfileBadge[] }) {
  const t = useT(members);
  if (badges.length === 0) return null;
  return (
    <ul className="profile-badges" aria-label={t("badge.title")}>
      {badges.map((badge) => (
        <li key={badge.kind}>
          <CardBadge badge={badge} />
        </li>
      ))}
    </ul>
  );
}

function CardBadge({ badge }: { badge: ProfileBadge }) {
  const { name, meaning } = useBadgeTexts(badge);
  const { trigger, tooltip } = useTooltip({ label: name, detail: meaning });
  return (
    <>
      <span
        className={`profile-badge is-${badge.kind}`}
        role="img"
        aria-label={`${name}: ${meaning}`}
        // Its tooltip shows on focus too.
        tabIndex={0}
        {...trigger}
      >
        <BadgeMark badge={badge} />
      </span>
      {tooltip}
    </>
  );
}

/** "Abzeichen" at the end of the settings area "Profil": every badge there
 * is, also those the person does not have. */
export function BadgeOverview() {
  const t = useT(members);
  const titleId = useId();
  return (
    <section className="badge-overview" aria-labelledby={titleId}>
      <h2 id={titleId}>{t("badge.title")}</h2>
      <p className="badge-overview__hint">{t("badge.hint")}</p>
      <ul aria-labelledby={titleId}>
        {ALL_BADGES.map((badge) => (
          <OverviewRow
            key={badge.kind === "age" ? badge.years : badge.kind}
            badge={badge}
          />
        ))}
      </ul>
    </section>
  );
}

function OverviewRow({ badge }: { badge: ProfileBadge }) {
  const { name, how } = useBadgeTexts(badge);
  return (
    <li>
      <span className={`profile-badge is-${badge.kind}`} aria-hidden="true">
        <BadgeMark badge={badge} />
      </span>
      <div>
        <strong>{name}</strong>
        <p>{how}</p>
      </div>
    </li>
  );
}
