//! What stands where in the call bar. The room decides, never the state of
//! the call: muting or a lost connection moves nothing.

use egui::{Rect, pos2, vec2};

use crate::theme::{control, space};

/// A control's angle, at its end: a click area of its own that opens the
/// control's devices.
pub const ANGLE: f32 = 20.0;
const HEIGHT: f32 = control::MD;
const PLAIN: f32 = HEIGHT;
const ANGLED: f32 = HEIGHT + ANGLE;
/// Twice a plain control and its angle; with its word in the second.
const MIC: f32 = 2.0 * PLAIN + ANGLE;
const MIC_WORDS: f32 = 160.0;
const GAP: f32 = space::S1;
/// Between the channel, the controls and "Verlassen".
const APART: f32 = space::S2;
const EDGE: f32 = space::S3;
/// The channel's name is worth its place from this width on, and has no
/// more than this.
const NAME: std::ops::Range<f32> = 72.0..240.0;

/// What the call has.
#[derive(Clone, Copy, Debug)]
pub struct Wants {
    /// How much wider "Live" and "Verlassen" are with their words.
    pub live_word: f32,
    pub leave_word: f32,
    /// The server allows the camera.
    pub camera: bool,
    /// The call has a whiteboard.
    pub board: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The connection: the channel's name, or without room only its sign.
    pub channel: Rect,
    pub named: bool,
    /// The controls have their words.
    pub words: bool,
    pub mic: Rect,
    pub headset: Rect,
    pub camera: Option<Rect>,
    pub live: Option<Rect>,
    pub board: Option<Rect>,
    /// "…", with what has no place of its own.
    pub more: Option<Rect>,
    pub leave: Rect,
}

/// What there is room for, in the order in which it goes: the words, the
/// channel's name, then camera, Live and whiteboard together: "…" takes the
/// place of the first of them.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Step {
    All,
    NoWords,
    NoName,
    NoPictures,
}

/// The bar's parts in `bar`. Microphone, headset and "Verlassen" always
/// have their place.
pub fn layout(bar: Rect, wants: Wants) -> Layout {
    use Step::*;
    [All, NoWords, NoName]
        .into_iter()
        .find_map(|step| fitted(bar, wants, step, false))
        .or_else(|| fitted(bar, wants, NoPictures, true))
        .expect("the last step takes any room")
}

fn fitted(bar: Rect, wants: Wants, step: Step, any: bool) -> Option<Layout> {
    let words = step == Step::All;
    let named = step < Step::NoName;
    let pictures = step < Step::NoPictures;
    let word = |width: f32| if words { width } else { 0.0 };
    let leave_w = PLAIN + word(wants.leave_word);
    let widths = [
        Some(if words { MIC_WORDS } else { MIC }),
        Some(ANGLED),
        (wants.camera && pictures).then_some(PLAIN),
        pictures.then(|| ANGLED + word(wants.live_word)),
        (wants.board && pictures).then_some(PLAIN),
        (!pictures).then_some(PLAIN),
    ];
    let shown = widths.iter().flatten().count() as f32;
    let controls = widths.iter().flatten().sum::<f32>() + GAP * (shown - 1.0);
    let channel = if named { NAME.start } else { PLAIN };
    let room = bar.width() - 2.0 * EDGE - 2.0 * APART;
    if !any && channel + controls + leave_w > room {
        return None;
    }
    let top = bar.top() + 1.0 + (bar.height() - 1.0 - HEIGHT) / 2.0;
    let part = |x: f32, width: f32| Rect::from_min_size(pos2(x, top), vec2(width, HEIGHT));
    let left = bar.left() + EDGE;
    let leave = part(bar.right() - EDGE - leave_w, leave_w);
    // In the middle of the bar, as far as its neighbours let it.
    let last = leave.left() - APART - controls;
    let mut x = (bar.center().x - controls / 2.0)
        .min(last)
        .max(left + channel + APART)
        .round();
    let channel_w = if named {
        (x - APART - left).min(NAME.end)
    } else {
        PLAIN
    };
    let mut next = |width: Option<f32>| {
        width.map(|width| {
            let rect = part(x, width);
            x += width + GAP;
            rect
        })
    };
    let [mic, headset, camera, live, board, more] = widths.map(&mut next);
    Some(Layout {
        channel: part(left, channel_w),
        named,
        words,
        mic: mic?,
        headset: headset?,
        camera,
        live,
        board,
        more,
        leave,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANTS: Wants = Wants {
        live_word: 30.0,
        leave_word: 66.0,
        camera: true,
        board: true,
    };

    fn at(width: f32, wants: Wants) -> Layout {
        layout(
            Rect::from_min_size(pos2(64.0, 304.0), vec2(width, 56.0)),
            wants,
        )
    }

    /// Every control of a layout, from the left.
    fn parts(l: &Layout) -> Vec<Rect> {
        [Some(l.channel), Some(l.mic), Some(l.headset)]
            .into_iter()
            .chain([l.camera, l.live, l.board, l.more, Some(l.leave)])
            .flatten()
            .collect()
    }

    /// From a window of 480 with the channel list open to a wide one.
    #[test]
    fn no_two_controls_meet_at_any_width() {
        for camera in [false, true] {
            for board in [false, true] {
                let wants = Wants {
                    camera,
                    board,
                    ..WANTS
                };
                for width in 304..2000 {
                    let l = at(width as f32, wants);
                    let parts = parts(&l);
                    for two in parts.windows(2) {
                        assert!(two[0].right() < two[1].left(), "{width}: {two:?}");
                    }
                    let bar = Rect::from_min_size(pos2(64.0, 304.0), vec2(width as f32, 56.0));
                    assert!(parts.iter().all(|p| bar.contains_rect(*p)), "{width}");
                }
            }
        }
    }

    #[test]
    fn what_goes_goes_in_its_order() {
        let mut seen = Vec::new();
        for width in (304..1400).rev() {
            let l = at(width as f32, WANTS);
            let has = [l.words, l.named, l.live.is_some()];
            if seen.last() != Some(&has) {
                seen.push(has);
            }
            assert_eq!(l.camera.is_some(), l.live.is_some());
            assert_eq!(l.board.is_some(), l.live.is_some());
            assert_eq!(l.more.is_some(), l.live.is_none(), "nothing is lost");
        }
        assert_eq!(
            seen,
            [
                [true, true, true],
                [false, true, true],
                [false, false, true],
                [false, false, false],
            ]
        );
    }
}
