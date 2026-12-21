//! How a person's name is drawn (GEL-82, GEL-321): which font, which
//! colour or gradient, and which role icon after it. Pure over the
//! payloads, so every place that draws a styled name asks the same thing;
//! the interface checks the colours against its theme.

use crate::models::{Member, NameFont, PersonStyle, RoleColor, ServerDetail, ServerTag};
use crate::rank;

/// Where a name's colour comes from, before the theme has its say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NamePaint {
    /// The place's own text colour.
    #[default]
    Plain,
    /// The highest role with a colour, as a gradient to `color2` when the
    /// role has one.
    Role {
        color: RoleColor,
        color2: Option<RoleColor>,
    },
    /// The person's own name colour: outside servers, or on a server where
    /// no role colours the name.
    Own(RoleColor),
}

/// The icon of the person's highest role that has one, after the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleIcon {
    pub emoji: String,
    /// The role's name: what screen readers read in place of the emoji.
    pub role: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameStyle {
    /// The person's own, on servers too.
    pub font: Option<NameFont>,
    pub paint: NamePaint,
    pub icon: Option<RoleIcon>,
    /// The server tag the person wears (GEL-98). Messages, the member list
    /// and the profile card draw it; other places leave it out.
    pub tag: Option<ServerTag>,
}

impl NameStyle {
    /// Outside servers (DMs, groups, friends): the person's own style.
    pub fn personal(person: &PersonStyle) -> Self {
        Self {
            font: person.name_font,
            paint: person.name_color.map_or(NamePaint::Plain, NamePaint::Own),
            icon: None,
            tag: person.tag.clone(),
        }
    }

    /// In `server`: the colour of the member's highest coloured role, else
    /// their own; the icon of their highest role with one.
    pub fn member(member: &Member, server: &ServerDetail) -> Self {
        let personal = Self::personal(&member.style);
        let paint =
            rank::color_role(member, server).map_or(personal.paint, |role| NamePaint::Role {
                color: role.color,
                color2: role.color2,
            });
        let icon = rank::icon_role(member, server).and_then(|role| {
            Some(RoleIcon {
                emoji: role.icon.clone()?,
                role: role.name.clone(),
            })
        });
        Self {
            paint,
            icon,
            ..personal
        }
    }

    /// An offline member in the member list: a plain name in its own
    /// font, without colour and icon, as on the web. Its tag stays.
    pub fn offline(self) -> Self {
        Self {
            paint: NamePaint::Plain,
            icon: None,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    const LENA: u128 = 1;
    const MODS: u128 = 10;
    const REGULARS: u128 = 11;
    const PLAIN: u128 = 12;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Mods (blue to violet, no icon) over Plain (no colour, a shield)
    /// over Regulars (green, a star). `person` is Lena's own style, as the
    /// server sends it; `roles` those she holds.
    fn server(person: serde_json::Value, roles: &[u128]) -> ServerDetail {
        let role = |n: u128, name: &str, position: i32, color: &str, extra: serde_json::Value| {
            let mut role = json!({
                "id": id(n), "server_id": id(100), "name": name, "color": color,
                "permissions": [], "position": position,
                "created_at": "2026-10-01T00:00:00Z",
            });
            role.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            role
        };
        let mut member = json!({
            "user_id": id(LENA), "name": "Lena", "username": "lena", "deactivated": false,
            "avatar_url": null, "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": "member",
            "role_ids": roles.iter().map(|r| id(*r)).collect::<Vec<_>>(),
        });
        member
            .as_object_mut()
            .unwrap()
            .extend(person.as_object().unwrap().clone());
        serde_json::from_value(json!({
            "id": id(100), "name": "Filmclub", "owner_id": id(99), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "permissions": [], "member_permissions": [], "blocked": false,
            "categories": [], "channels": [], "members": [member], "emoji": [],
            "roles": [
                role(MODS, "Mods", 0, "blue", json!({"color2": "violet", "icon": null})),
                role(PLAIN, "Plain", 1, "none", json!({"icon": "🛡️"})),
                role(REGULARS, "Regulars", 2, "green", json!({"icon": "⭐"})),
            ],
        }))
        .unwrap()
    }

    fn style(person: serde_json::Value, roles: &[u128]) -> NameStyle {
        let s = server(person, roles);
        NameStyle::member(&s.members[0], &s)
    }

    #[test]
    fn a_coloured_role_beats_the_own_colour_and_the_font_stays() {
        let own = json!({"name_font": "italic", "name_color": "pink"});
        let s = style(own.clone(), &[MODS, REGULARS]);
        assert_eq!(s.font, Some(NameFont::Italic));
        assert_eq!(
            s.paint,
            NamePaint::Role {
                color: RoleColor::Blue,
                color2: Some(RoleColor::Violet)
            }
        );
        // A role without a colour gives none: the own colour shows.
        assert_eq!(
            style(own.clone(), &[PLAIN]).paint,
            NamePaint::Own(RoleColor::Pink)
        );
        assert_eq!(style(own, &[]).paint, NamePaint::Own(RoleColor::Pink));
        assert_eq!(style(json!({}), &[]).paint, NamePaint::Plain);
    }

    #[test]
    fn the_icon_is_the_highest_role_with_one() {
        let s = style(json!({}), &[MODS, PLAIN, REGULARS]);
        assert_eq!(
            s.icon,
            Some(RoleIcon {
                emoji: "🛡️".into(),
                role: "Plain".into()
            })
        );
        // The colour still comes from Mods, which has no icon.
        assert!(matches!(
            s.paint,
            NamePaint::Role {
                color: RoleColor::Blue,
                ..
            }
        ));
        assert_eq!(style(json!({}), &[REGULARS]).icon.unwrap().role, "Regulars");
        assert_eq!(style(json!({}), &[MODS]).icon, None);
    }

    #[test]
    fn outside_servers_and_offline() {
        let person = PersonStyle {
            name_font: Some(NameFont::Bold),
            name_color: Some(RoleColor::Teal),
            tag: None,
        };
        let s = NameStyle::personal(&person);
        assert_eq!(s.paint, NamePaint::Own(RoleColor::Teal));
        assert_eq!(s.font, Some(NameFont::Bold));
        let offline = style(json!({"name_font": "light"}), &[MODS, PLAIN]).offline();
        assert_eq!(offline.paint, NamePaint::Plain);
        assert_eq!(offline.font, Some(NameFont::Light));
        assert!(offline.icon.is_none());
    }

    /// The server sends a tag only where it may show, so every styled name
    /// has it, an offline one too (GEL-98).
    #[test]
    fn the_server_tag_goes_along_with_the_name() {
        let tag = json!({"server_id": id(200), "text": "FILM", "emoji": null});
        let s = style(json!({"tag": tag}), &[MODS]);
        let text = |s: &NameStyle| s.tag.as_ref().map(|t| t.text.clone());
        assert_eq!(text(&s).as_deref(), Some("FILM"));
        assert_eq!(text(&s.offline()).as_deref(), Some("FILM"));
        assert_eq!(style(json!({"tag": null}), &[MODS]).tag, None);
    }

    /// A v0.28 server sends neither the person's style nor `color2` and
    /// `icon`: the role's one colour, no icon, the place's own font.
    #[test]
    fn a_v028_server() {
        let mut s = server(json!({}), &[MODS]);
        for role in &mut s.roles {
            role.color2 = None;
            role.icon = None;
        }
        let v028 = NameStyle::member(&s.members[0], &s);
        assert_eq!(
            v028,
            NameStyle {
                font: None,
                paint: NamePaint::Role {
                    color: RoleColor::Blue,
                    color2: None
                },
                icon: None,
                tag: None,
            }
        );
    }
}
