//! Whether a touch panel reports evenly (D27, D137), read from its reports. Cheap touch controllers hold back a finger
//! that does not move fast: they report it creeping one pixel per report, then catch up in one or two jumps of 5 to 13
//! pixels, over and over (on the reference phone every 25 to 50 ms, up to some 1000 pixels a second). Followed as
//! reported, the picture moves in fits, however evenly the frames come.
//!
//! What gives it away is how much a step differs from the one before it, over how far the finger went: a finger cannot
//! change its speed that much from one report to the next. Only a moving finger that is not fast says something: at rest
//! there are no steps, and fast ones are reported evenly by every panel seen.

use crate::decode::Point;
use std::collections::VecDeque;

/// The speeds (display units per second) at which the panel is judged.
const FROM: f32 = 125.0;
const TO: f32 = 550.0;
/// The reports a speed is taken over, and the longest stretch they may span.
const OVER: usize = 6;
const SPAN_NS: u64 = 100_000_000;
/// So much change (units) is the panel's own grid of whole pixels.
const GRID: f32 = 1.0;
/// Change over travel from which a panel reports in fits. Recorded fingers on one that does: 0.2 to 0.6; the same
/// paths reported evenly every 4 to 8 ms: 0.00 to 0.1.
const FITS: f32 = 0.13;
/// And once it does, under this it no longer counts so: near one limit it would be followed now one way, now the other.
const EVEN: f32 = 0.09;
/// Reports judged before the panel counts as known, and after which the older half of them fades.
const KNOWN: u32 = 100;
const FADE: u32 = 800;

/// How evenly the panel reports. `unit`: display pixels per unit (the limits are sizes a finger feels).
pub struct Steady {
    unit: f32,
    /// The first finger's newest reports: (time, x, y), newest last.
    seen: VecDeque<(u64, f32, f32)>,
    finger: Option<u32>,
    /// Sums over the reports judged: steps' change, travel (units).
    change: f32,
    travel: f32,
    judged: u32,
    /// What it was last taken to do.
    said: bool,
}

impl Default for Steady {
    fn default() -> Steady {
        Steady { unit: 1.0, seen: VecDeque::new(), finger: None, change: 0.0, travel: 0.0, judged: 0, said: true }
    }
}

impl Steady {
    pub fn set_unit(&mut self, unit: f32) {
        if unit.is_finite() && unit > 0.0 {
            self.unit = unit;
        }
    }

    /// Whether the panel reports in fits. One not known yet is taken to: that costs an even one a little time, for a
    /// swipe or two, and the other way round the first swipes would jerk.
    pub fn fits(&self) -> bool {
        self.judged < KNOWN || self.change > if self.said { EVEN } else { FITS } * self.travel
    }

    /// The fingers changed: their steps start afresh, what is known of the panel stays.
    pub fn start(&mut self, time_ns: u64, points: &[Point]) {
        self.said = self.fits();
        self.seen.clear();
        self.finger = points.first().map(|p| p.id);
        if let Some(p) = points.first() {
            self.seen.push_back((time_ns, p.x, p.y));
        }
    }

    /// A move of the same fingers. (Times run forwards and positions are numbers: [`crate::resample`] checked.)
    pub fn feed(&mut self, time_ns: u64, points: &[Point]) {
        let Some(p) = points.iter().find(|p| Some(p.id) == self.finger) else { return };
        self.seen.push_back((time_ns, p.x, p.y));
        if self.seen.len() > OVER {
            self.seen.pop_front();
        }
        let back = |n: usize| self.seen.len().checked_sub(n).and_then(|i| self.seen.get(i)).copied();
        let (Some(a), Some(b), Some(c), Some(first)) = (back(3), back(2), back(1), back(OVER)) else { return };
        let span = time_ns.saturating_sub(first.0);
        if span == 0 || span > SPAN_NS {
            return;
        }
        let went = (c.1 - first.1).hypot(c.2 - first.2) / self.unit;
        let speed = went / (span as f32 / 1e9);
        if !(FROM..TO).contains(&speed) {
            return;
        }
        let change = (c.1 - 2.0 * b.1 + a.1).hypot(c.2 - 2.0 * b.2 + a.2) / self.unit;
        self.change += (change - GRID).max(0.0);
        self.travel += went / (OVER - 1) as f32;
        self.judged += 1;
        if self.judged >= FADE {
            (self.change, self.travel, self.judged) = (self.change / 2.0, self.travel / 2.0, self.judged / 2);
        }
    }

    /// A panel already known, for tests.
    #[cfg(test)]
    pub fn known(fits: bool) -> Steady {
        // (As if judged so long that a test's few reports change nothing.)
        let change = if fits { 1e6 } else { 0.0 };
        Steady { change, travel: 1e6, judged: KNOWN, ..Steady::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finger's steps (pixels), `every` ns apart, down again every 60 reports; whether the panel then counts as one
    /// that reports in fits.
    fn judge(steps: &[f32], every: u64, unit: f32) -> (bool, u32) {
        let mut s = Steady::default();
        s.set_unit(unit);
        let pt = |y: f32| [Point { id: 7, x: 100.0, y, pressure: 1.0 }];
        let (mut t, mut y) = (1_000_000_000, 0.0);
        s.start(t, &pt(y));
        for (i, d) in steps.iter().cycle().take(600).enumerate() {
            (t, y) = (t + every, y + d);
            if i % 60 == 59 {
                s.start(t, &pt(y));
            } else {
                s.feed(t, &pt(y));
            }
        }
        (s.fits(), s.judged)
    }

    #[test]
    fn a_panel_is_known_by_its_reports() {
        assert!(Steady::default().fits(), "not known yet");
        // As the reference phone's panel reported fingers moving evenly (2026-12-21, 2026-12-29).
        for steps in
            [&[1.0, 1.0, 7.0, 11.0][..], &[1.0, 1.0, 1.0, 1.0, 6.0, 10.0], &[1.0, 8.0, 12.0, 9.0, 8.0, 8.0, 7.0, 1.0]]
        {
            let (fits, judged) = judge(steps, 8_300_000, 2.0);
            assert!(fits && judged >= KNOWN, "{steps:?} {judged}");
        }
        // Even ones, their steps whole pixels: at 120, 240 and 60 reports a second.
        for (steps, every) in
            [(&[5.0, 6.0][..], 8_300_000), (&[2.0, 3.0, 2.0, 2.0], 4_200_000), (&[10.0, 11.0, 12.0, 11.0], 16_700_000)]
        {
            let (fits, judged) = judge(steps, every, 2.0);
            assert!(!fits && judged >= KNOWN, "{steps:?} {judged}");
        }
    }

    #[test]
    fn a_finger_at_rest_or_fast_says_nothing() {
        assert_eq!(judge(&[0.0, 1.0, 0.0, 0.0], 8_300_000, 2.0).1, 0);
        assert_eq!(judge(&[25.0, 40.0], 8_300_000, 2.0).1, 0);
    }

    #[test]
    fn the_limits_are_sizes_on_the_screen_not_pixels() {
        let twice = |s: &[f32]| s.iter().map(|d| d * 2.0).collect::<Vec<f32>>();
        for steps in [[1.0, 1.0, 7.0, 11.0], [5.0, 6.0, 5.0, 6.0]] {
            assert_eq!(judge(&steps, 8_300_000, 1.5), judge(&twice(&steps), 8_300_000, 3.0));
        }
    }

    #[test]
    fn what_is_known_can_change() {
        let mut s = Steady::known(true);
        (s.change, s.travel) = (100.0, 200.0);
        let pt = |y: f32| [Point { id: 1, x: 0.0, y, pressure: 1.0 }];
        s.start(0, &pt(0.0));
        for i in 1..3000u64 {
            s.feed(i * 8_300_000, &pt(i as f32 * 3.0));
        }
        assert!(!s.fits());
        assert!(s.judged < FADE);
    }
}
