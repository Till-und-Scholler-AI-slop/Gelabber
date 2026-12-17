//! "Als ungelesen markieren" holds the pane's own mark read (GEL-225), as
//! the web's does: until the pane shows another conversation (a fresh
//! `PaneState` has no hold), until the reader left the end, came back and
//! stayed there for [`SETTLE`] seconds, or until the conversation is marked
//! read. A failed request ends it at once.

use gelabber_client::OpState;

/// How long the view stays at the end before the hold ends.
pub const SETTLE: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnreadHold {
    view: View,
    /// The request was answered: from then on, nothing unread means the
    /// conversation was marked read.
    answered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    /// At the end where the hold began: staying there ends nothing.
    StillAtEnd,
    Away,
    /// Back at the end since this time.
    Back(f64),
}

/// What one frame shows the hold.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// The list shows the newest messages.
    pub at_end: bool,
    /// Seconds, as `egui::InputState::time`.
    pub now: f64,
    /// The `unread:<channel>` request.
    pub asked: Option<&'a OpState>,
    /// The conversation's read row counts something unread.
    pub unread: bool,
}

/// The hold after a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Held(UnreadHold),
    /// The request's answer arrived this frame: "Neu" moves to it.
    Answered(UnreadHold),
    Over,
}

impl UnreadHold {
    pub fn begin(at_end: bool) -> Self {
        Self {
            view: if at_end { View::StillAtEnd } else { View::Away },
            answered: false,
        }
    }

    pub fn step(self, frame: Frame) -> Step {
        let answered = match frame.asked {
            Some(OpState::Failed(_)) => return Step::Over,
            Some(OpState::Done) => true,
            _ => false,
        };
        if self.answered && !frame.unread {
            return Step::Over;
        }
        let view = match (self.view, frame.at_end) {
            (_, false) => View::Away,
            (View::StillAtEnd, true) => View::StillAtEnd,
            (View::Away, true) => View::Back(frame.now),
            (View::Back(since), true) if frame.now - since >= SETTLE => return Step::Over,
            (View::Back(since), true) => View::Back(since),
        };
        let next = Self { view, answered };
        if answered && !self.answered {
            Step::Answered(next)
        } else {
            Step::Held(next)
        }
    }

    /// When the hold ends unless the view moves: a repaint is due then.
    pub fn ends_at(&self) -> Option<f64> {
        match self.view {
            View::Back(since) => Some(since + SETTLE),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(at_end: bool, now: f64, asked: Option<&OpState>, unread: bool) -> Frame<'_> {
        Frame {
            at_end,
            now,
            asked,
            unread,
        }
    }

    fn held(step: Step) -> UnreadHold {
        match step {
            Step::Held(hold) | Step::Answered(hold) => hold,
            Step::Over => panic!("the hold ended"),
        }
    }

    const DONE: Option<&OpState> = Some(&OpState::Done);

    /// Staying at the end where the hold began does not end it; leaving,
    /// coming back and staying there for two seconds does.
    #[test]
    fn coming_back_to_the_end_and_staying_ends_the_hold() {
        let mut hold = UnreadHold::begin(true);
        assert!(matches!(
            hold.step(frame(true, 0.1, Some(&OpState::Pending), false)),
            Step::Held(_)
        ));
        hold = match hold.step(frame(true, 0.2, DONE, true)) {
            Step::Answered(hold) => hold,
            other => panic!("the answer expected: {other:?}"),
        };
        hold = held(hold.step(frame(true, 30.0, DONE, true)));
        assert_eq!(hold.ends_at(), None);
        hold = held(hold.step(frame(false, 31.0, DONE, true)));
        hold = held(hold.step(frame(true, 32.0, DONE, true)));
        assert_eq!(hold.ends_at(), Some(34.0));
        // Away again before the two seconds: they count afresh.
        hold = held(hold.step(frame(false, 33.0, DONE, true)));
        hold = held(hold.step(frame(true, 35.0, DONE, true)));
        hold = held(hold.step(frame(true, 36.9, DONE, true)));
        assert_eq!(hold.step(frame(true, 37.0, DONE, true)), Step::Over);
    }

    /// Not at the end when the hold began: the first return counts.
    #[test]
    fn begun_away_from_the_end_the_first_return_counts() {
        let mut hold = UnreadHold::begin(false);
        hold = held(hold.step(frame(true, 1.0, DONE, true)));
        assert_eq!(hold.ends_at(), Some(3.0));
        assert_eq!(hold.step(frame(true, 3.0, DONE, true)), Step::Over);
    }

    /// Marked read once the answer is in (menu, Esc, dialog) or a failed
    /// request ends the hold; nothing unread before the answer does not.
    #[test]
    fn a_mark_read_or_a_failure_ends_the_hold() {
        let hold = UnreadHold::begin(true);
        let pending = Some(&OpState::Pending);
        let waiting = held(hold.step(frame(true, 0.1, pending, false)));
        let answered = held(waiting.step(frame(true, 0.2, DONE, true)));
        assert_eq!(answered.step(frame(true, 0.3, DONE, false)), Step::Over);
        let failed = OpState::Failed(gelabber_client::ApiError::Transport {
            fault: gelabber_client::NetworkFault::Unreachable,
            detail: "weg".into(),
        });
        assert_eq!(
            waiting.step(frame(true, 0.2, Some(&failed), false)),
            Step::Over
        );
    }
}
