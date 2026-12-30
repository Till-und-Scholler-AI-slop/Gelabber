import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import type { ProfileBadge } from "../profile/badges.ts";
import { CrownIcon, ShieldIcon, StarIcon } from "./Icons.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";
import "./profileBadges.css";

const ICONS = { operator: ShieldIcon, owner: CrownIcon, age: StarIcon };

/** What a badge is called, and what it means. */
function useBadgeTexts(badge: ProfileBadge) {
  const t = useT(members);
  switch (badge.kind) {
    case "operator":
      return {
        name: t("badge.operator"),
        meaning: t("badge.operator.meaning"),
      };
    case "owner":
      return {
        name: t("badge.owner"),
        meaning: t("badge.owner.meaning"),
      };
    case "age": {
      const count = { count: badge.years };
      return {
        name: t("badge.age", count),
        meaning: t("badge.age.meaning", count),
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
