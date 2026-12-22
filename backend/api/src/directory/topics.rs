//! What a listing can be about (GEL-168): one key of a short fixed list,
//! which the column's check (migration 0140) repeats. The clients name the
//! keys in the reader's language.

/// The topic of a listing whose owner was never asked for one.
pub const OTHER: &str = "other";

/// The keys, in the order the clients show them.
pub const TOPICS: &[&str] = &[
    "gaming",
    "music",
    "art",
    "tech",
    "study",
    "community",
    OTHER,
];

/// The listed key equal to `key`, if any.
pub fn find(key: &str) -> Option<&'static str> {
    TOPICS.iter().copied().find(|known| *known == key)
}
