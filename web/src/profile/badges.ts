// The badges of a profile card (GEL-106): each follows from a fact the
// profile or the server already carries, so nothing is recorded for them.
// The desktop app has the same rules (desktop/client/src/badges.rs).

/** The ages an account has a badge for, in full calendar years. */
const AGE_STEPS = [1, 2, 5] as const;

export type ProfileBadge =
  | { kind: "operator" }
  | { kind: "owner" }
  | { kind: "age"; years: (typeof AGE_STEPS)[number] };

/** Every badge there is, in the order cards show them. */
export const ALL_BADGES: readonly ProfileBadge[] = [
  { kind: "operator" },
  { kind: "owner" },
  ...AGE_STEPS.map((years) => ({ kind: "age", years }) as const),
];

export type BadgeFacts = {
  /** Absent until the profile is there. */
  created_at?: string | undefined;
  /** What `GET /api/users/{id}` says: an operator who shows it. */
  operator?: boolean | undefined;
  /** Owns the server the profile was opened from. */
  owner?: boolean | undefined;
  deactivated?: boolean | undefined;
};

/** The badges someone's card shows at `now`: one per kind at most, the age
 * by its highest step. */
export function badgesOf(facts: BadgeFacts, now: number): ProfileBadge[] {
  if (facts.deactivated) return [];
  const years = facts.created_at
    ? fullYears(new Date(facts.created_at), new Date(now))
    : 0;
  const step = AGE_STEPS.findLast((step) => years >= step);
  return ALL_BADGES.filter((badge) =>
    badge.kind === "age" ? badge.years === step : facts[badge.kind] === true,
  );
}

/** By the local calendar, as the card's "Konto erstellt" reads. Someone from
 * 29 February has their year full on 1 March in other years. */
function fullYears(from: Date, to: Date): number {
  const months =
    (to.getFullYear() - from.getFullYear()) * 12 +
    (to.getMonth() - from.getMonth()) -
    (to.getDate() < from.getDate() ? 1 : 0);
  return Math.floor(months / 12);
}
