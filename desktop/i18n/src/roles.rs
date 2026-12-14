//! Roles (web/src/i18n/catalogs/roles.ts): the fixed roles, the access
//! summary of a channel and the lock on a limited channel.

crate::strings! {
    owner = "Inhaber" | "Owner";
    /// A member holding a role with `administrator` (GEL-99).
    administrator = "Administrator" | "Administrator";
    base = "Alle Mitglieder" | "All members";
    owner_only = "Nur Inhaber" | "Owner only";
    limited_label = "Nur für bestimmte Rollen" | "Limited to certain roles";
}
