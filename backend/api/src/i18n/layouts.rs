//! The starter layouts "Server erstellen" offers (GEL-142), in the
//! creator's language. Only what every new server starts with keeps a
//! [`Starter`] key and so changes with its reader's language; everything
//! else is named once.

use serde::Serialize;

use super::{Locale, Starter};
use crate::servers::channel::{AudioQuality, ChannelKind};
use crate::servers::layout::{Access, Category, Channel, Layout, Role};
use crate::servers::permissions::Permissions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StarterLayout {
    Empty,
    Friends,
    Gaming,
    Study,
}

/// German, English.
type Words = [&'static str; 2];

/// A channel of a starter layout.
enum Room {
    Starter(Starter),
    Named(Words),
}

use Room::Named;

const GENERAL: Room = Room::Starter(Starter::General);
const LIVING_ROOM: Room = Room::Starter(Starter::LivingRoom);

fn word(words: Words, locale: Locale) -> &'static str {
    match locale {
        Locale::De => words[0],
        Locale::En => words[1],
    }
}

impl StarterLayout {
    /// As the dialog lists them; it starts on the first.
    pub const ALL: [Self; 4] = [Self::Empty, Self::Friends, Self::Gaming, Self::Study];

    /// How `POST /api/servers` names it: never the shape of a template code.
    pub fn id(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Friends => "friends",
            Self::Gaming => "gaming",
            Self::Study => "study",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.id() == id)
    }

    pub fn name(self, locale: Locale) -> &'static str {
        let words = match self {
            Self::Empty => ["Leer", "Empty"],
            Self::Friends => ["Freunde", "Friends"],
            Self::Gaming => ["Spielegruppe", "Gaming group"],
            Self::Study => ["Lerngruppe", "Study group"],
        };
        word(words, locale)
    }

    pub fn layout(self, locale: Locale) -> Layout {
        let (text, voice, roles): (&[Room], &[Room], &[(Words, &str)]) = match self {
            Self::Empty => (&[GENERAL], &[LIVING_ROOM], &[]),
            Self::Friends => (
                &[
                    GENERAL,
                    Named(["fotos", "photos"]),
                    Named(["pläne", "plans"]),
                ],
                &[LIVING_ROOM, Named(["Spielzimmer", "Game room"])],
                &[
                    (["Familie", "Family"], "coral"),
                    (["Freunde", "Friends"], "teal"),
                ],
            ),
            Self::Gaming => (
                &[
                    GENERAL,
                    Named(["mitspieler-gesucht", "looking-for-players"]),
                    Named(["clips", "clips"]),
                ],
                &[
                    LIVING_ROOM,
                    Named(["Runde 1", "Group 1"]),
                    Named(["Runde 2", "Group 2"]),
                ],
                &[
                    (["Stammgruppe", "Regulars"], "violet"),
                    (["Gäste", "Guests"], "amber"),
                ],
            ),
            Self::Study => (
                &[
                    GENERAL,
                    Named(["fragen", "questions"]),
                    Named(["termine", "dates"]),
                    Named(["unterlagen", "materials"]),
                ],
                &[
                    Named(["Lernraum", "Study room"]),
                    Named(["Gruppenarbeit", "Group work"]),
                    Named(["Pause", "Break"]),
                ],
                &[
                    (["Lehrende", "Teachers"], "blue"),
                    (["Lernende", "Learners"], "green"),
                ],
            ),
        };
        let category = |starter: Starter| Category {
            name: starter.name(locale).to_owned(),
            starter_key: Some(starter),
            access: Access::default(),
        };
        let channels = [(text, ChannelKind::Text), (voice, ChannelKind::Voice)];
        Layout::new(
            roles
                .iter()
                .map(|&(name, color)| Role {
                    name: word(name, locale).to_owned(),
                    color: color.to_owned(),
                    color2: None,
                    icon: None,
                    description: None,
                    permissions: Permissions::NONE,
                    hoist: false,
                    mentionable: false,
                    self_assignable: false,
                })
                .collect(),
            vec![
                category(Starter::TextChannels),
                category(Starter::VoiceChannels),
            ],
            channels
                .into_iter()
                .enumerate()
                .flat_map(|(category, (rooms, kind))| {
                    rooms.iter().map(move |room| {
                        let (name, starter_key) = match room {
                            Room::Starter(starter) => (starter.name(locale), Some(*starter)),
                            Named(words) => (word(*words, locale), None),
                        };
                        Channel {
                            name: name.to_owned(),
                            starter_key,
                            kind,
                            category: Some(category),
                            user_limit: None,
                            audio_quality: AudioQuality::default(),
                            topic: None,
                            content_warning: None,
                            require_tag: false,
                            tags: Vec::new(),
                            access: Access::default(),
                        }
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the server makes is what the dialog showed: no name changes on
    /// the way through the rules.
    #[test]
    fn every_starter_layout_follows_the_rules() {
        for starter in StarterLayout::ALL {
            for locale in [Locale::De, Locale::En] {
                let layout = starter.layout(locale);
                assert_eq!(layout.clone().check(), Ok(layout), "{starter:?} {locale:?}");
            }
        }
    }
}
