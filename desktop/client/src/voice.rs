//! A voice message's length and picture (v0.23, GEL-309), as the sender
//! measured them.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::{Attachment, OutgoingFile};

/// The `voice` object of an attachment and of its presign request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voice {
    pub duration_ms: u32,
    /// Base64 of one byte of loudness per equal part of the recording.
    waveform: String,
}

impl Voice {
    pub fn new(duration_ms: u32, waveform: &[u8]) -> Self {
        Self {
            duration_ms,
            waveform: STANDARD.encode(waveform),
        }
    }

    /// The bars, 0..=255; none if the sender's text is no base64.
    pub fn waveform(&self) -> Vec<u8> {
        STANDARD.decode(&self.waveform).unwrap_or_default()
    }

    /// What stands where another file is named: "Sprachnachricht (0:42)".
    pub fn name(&self) -> String {
        gelabber_i18n::chat::voice_message(self.duration_ms)
    }
}

impl Attachment {
    /// The file as lists, quotes and notifications name it.
    pub fn shown_name(&self) -> String {
        shown_name(&self.filename, self.voice.as_ref())
    }
}

impl OutgoingFile {
    /// As [`Attachment::shown_name`].
    pub fn shown_name(&self) -> String {
        shown_name(&self.filename, self.voice.as_ref())
    }
}

fn shown_name(filename: &str, voice: Option<&Voice>) -> String {
    voice.map_or_else(|| filename.to_owned(), Voice::name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_message_is_named_by_its_length_and_another_file_by_its_name() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let file = |voice| Attachment {
            filename: "Sprachnachricht.ogg".into(),
            voice,
            ..Attachment::default()
        };
        let named = |ms| file(Some(Voice::new(ms, &[0; 100]))).shown_name();
        assert_eq!(named(42_400), "Sprachnachricht (0:42)");
        assert_eq!(named(1), "Sprachnachricht (0:01)");
        assert_eq!(named(599_600), "Sprachnachricht (10:00)");
        assert_eq!(file(None).shown_name(), "Sprachnachricht.ogg");
    }

    #[test]
    fn the_picture_survives_the_way_over_the_server() {
        let bars: Vec<u8> = (0..100).collect();
        let json = serde_json::to_string(&Voice::new(1234, &bars)).unwrap();
        let voice: Voice = serde_json::from_str(&json).unwrap();
        assert_eq!((voice.duration_ms, voice.waveform()), (1234, bars));
        let broken: Voice = serde_json::from_str(r#"{"duration_ms":1,"waveform":"%%"}"#).unwrap();
        assert!(broken.waveform().is_empty());
    }
}
