//! Where an app is in its life (D139): in sight, out of sight, or frozen. A plain state machine: the frame loop
//! says whether the app can be seen, and does what this answers. An app is out of sight when its window has left
//! the screen, and also under the lock screen and with the screen off.

/// How long an app out of sight may still run, to save (nanoseconds).
pub const GRACE: u64 = 5_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Shown,
    /// Out of sight since then.
    Hidden(u64),
    Frozen,
}

/// What the shell does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Tell it that it is hidden.
    Hide,
    /// Its time to save is over: no processor time from here.
    Freeze,
    /// Tell it that it is shown; first let it go on if it was frozen.
    Show { thaw: bool },
}

#[derive(Debug)]
pub struct Life(State);

impl Default for Life {
    fn default() -> Self {
        Life(State::Shown)
    }
}

impl Life {
    /// The app can be seen, or not, at `now`.
    pub fn seen(&mut self, seen: bool, now: u64) -> Option<Do> {
        let (next, what) = match (self.0, seen) {
            (State::Shown, false) => (State::Hidden(now), Do::Hide),
            (State::Hidden(_), true) => (State::Shown, Do::Show { thaw: false }),
            (State::Frozen, true) => (State::Shown, Do::Show { thaw: true }),
            (State::Hidden(t), false) if now.saturating_sub(t) >= GRACE => (State::Frozen, Do::Freeze),
            _ => return None,
        };
        self.0 = next;
        Some(what)
    }

    /// Nanoseconds until it is to be frozen.
    pub fn next_in(&self, now: u64) -> Option<u64> {
        match self.0 {
            State::Hidden(t) => Some(t.saturating_add(GRACE).saturating_sub(now)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_then_frozen_after_its_time_and_back_at_once() {
        let mut l = Life::default();
        assert_eq!((l.seen(true, 0), l.next_in(0)), (None, None));
        assert_eq!(l.seen(false, 10), Some(Do::Hide));
        assert_eq!(l.next_in(11), Some(GRACE - 1));
        assert_eq!(l.seen(false, GRACE), None, "told once, still its time");
        assert_eq!(l.seen(false, 10 + GRACE), Some(Do::Freeze));
        assert_eq!((l.seen(false, 20 + GRACE), l.next_in(20 + GRACE)), (None, None));
        assert_eq!(l.seen(true, 30 + GRACE), Some(Do::Show { thaw: true }));
        // Back within its time: never frozen, and the time starts anew at the next leave.
        assert_eq!(l.seen(false, 40 + GRACE), Some(Do::Hide));
        assert_eq!(l.seen(true, 41 + GRACE), Some(Do::Show { thaw: false }));
        assert_eq!(l.seen(false, 3 * GRACE), Some(Do::Hide));
        assert_eq!(l.seen(false, 3 * GRACE + 1), None);
    }
}
