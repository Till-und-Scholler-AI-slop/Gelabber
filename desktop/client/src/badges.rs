//! The badges of a profile card (GEL-106): each follows from a fact the
//! profile or the server already carries, so nothing is recorded for them.
//! The web has the same rules (web/src/profile/badges.ts).

use chrono::{Local, NaiveDate};

use crate::models::Timestamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Badge {
    Operator,
    Owner,
    /// The account is this many full calendar years old, or older.
    Age(u8),
}

/// Every badge there is, in the order cards show them.
pub const ALL: [Badge; 5] = [
    Badge::Operator,
    Badge::Owner,
    Badge::Age(1),
    Badge::Age(2),
    Badge::Age(5),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct BadgeFacts {
    /// `None` until the profile is there.
    pub created_at: Option<Timestamp>,
    /// What `GET /api/users/{id}` says: an operator who shows it.
    pub operator: bool,
    /// Owns the server the profile was opened from.
    pub owner: bool,
    pub deactivated: bool,
}

impl BadgeFacts {
    /// The badges someone's card shows at `now`: one per kind at most, the
    /// age by its highest step.
    pub fn badges(&self, now: Timestamp) -> Vec<Badge> {
        if self.deactivated {
            return Vec::new();
        }
        // By the local calendar, as the card's "Konto erstellt" reads.
        let day = |at: Timestamp| at.with_timezone(&Local).date_naive();
        let age = self
            .created_at
            .and_then(|created| age_step(day(created), day(now)));
        ALL.into_iter()
            .filter(|badge| match badge {
                Badge::Operator => self.operator,
                Badge::Owner => self.owner,
                Badge::Age(_) => Some(*badge) == age,
            })
            .collect()
    }
}

/// Someone from 29 February has their year full on 1 March in other years.
fn age_step(created: NaiveDate, today: NaiveDate) -> Option<Badge> {
    let full = today.years_since(created)?;
    ALL.into_iter()
        .rfind(|badge| matches!(badge, Badge::Age(years) if full >= u32::from(*years)))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    // The same cases as web/src/profile/badges.test.ts.

    /// Local noon: the anniversary is by the viewer's calendar.
    fn at(date: &str) -> Timestamp {
        let noon = date.parse::<NaiveDate>().unwrap().and_hms_opt(12, 0, 0);
        let local = Local.from_local_datetime(&noon.unwrap()).unwrap();
        local.to_utc()
    }

    #[test]
    fn the_age_is_the_highest_full_step() {
        for (created, now, expected) in [
            ("2025-12-22", "2026-12-21", None),
            ("2025-12-21", "2026-12-21", Some(1)),
            ("2024-12-22", "2026-12-21", Some(1)),
            ("2024-12-21", "2026-12-21", Some(2)),
            ("2021-12-22", "2026-12-21", Some(2)),
            ("2021-12-21", "2026-12-21", Some(5)),
            ("2001-01-01", "2026-12-21", Some(5)),
            // A leap day's year is full on 1 March.
            ("2024-02-29", "2025-02-28", None),
            ("2024-02-29", "2025-03-01", Some(1)),
            // A clock behind the server's.
            ("2026-12-22", "2026-12-21", None),
        ] {
            let facts = BadgeFacts {
                created_at: Some(at(created)),
                ..BadgeFacts::default()
            };
            let expected: Vec<Badge> = expected.map(Badge::Age).into_iter().collect();
            assert_eq!(facts.badges(at(now)), expected, "{created} on {now}");
        }
    }

    #[test]
    fn the_operator_comes_first_then_the_owner_then_the_age() {
        let all = BadgeFacts {
            created_at: Some(at("2020-01-01")),
            operator: true,
            owner: true,
            deactivated: false,
        };
        let now = at("2026-12-21");
        assert_eq!(
            all.badges(now),
            [Badge::Operator, Badge::Owner, Badge::Age(5)]
        );
        assert_eq!(BadgeFacts::default().badges(now), []);
        let deactivated = BadgeFacts {
            deactivated: true,
            ..all
        };
        assert_eq!(deactivated.badges(now), []);
    }
}
