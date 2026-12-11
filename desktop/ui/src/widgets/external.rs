//! A click that leaves the app for the browser (GEL-270): a small arrow
//! out of a box after the entry, and "Öffnet im Browser" as the entry's
//! description for screen readers.

use egui::{Color32, Painter, Response, pos2};
use gelabber_i18n::app as texts;

use crate::icons::{self, Icon};

/// The mark, smaller than an entry's 16px icons.
const SIZE: f32 = 12.0;
/// What the mark takes after a label: the gap and the mark.
pub const ROOM: f32 = 6.0 + SIZE;

/// Marks the entry of `response`: the mark ends at `right`, centred on
/// `mid_y`, in `color`; and the description.
pub fn mark(painter: &Painter, response: &Response, right: f32, mid_y: f32, color: Color32) {
    paint(painter, right, mid_y, color);
    describe(response);
}

/// The mark alone, for a widget that describes its entry itself.
pub fn paint(painter: &Painter, right: f32, mid_y: f32, color: Color32) {
    let min = pos2(right - SIZE, mid_y - SIZE / 2.0);
    icons::paint(painter, Icon::External, min, SIZE, color);
}

/// "Öffnet im Browser" on the entry's node.
pub fn describe(response: &Response) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_description(texts::opens_in_browser());
    });
}
